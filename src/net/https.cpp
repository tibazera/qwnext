#include "net/https.h"

#include <algorithm>
#include <cctype>
#include <cstdlib>
#include <string_view>
#include <vector>

#ifdef _WIN32
#include <windows.h>
#include <winhttp.h>
#else
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <spawn.h>
#include <sys/socket.h>
#include <sys/wait.h>
#include <unistd.h>

#include <chrono>
extern char** environ;
#endif

namespace qw {
namespace {
constexpr size_t kMost = 1u << 20;
const char* const kAgent = "QWNext";

bool safeValue(const std::string& s) {  // may stand in a header
    return s.size() <= 400 && std::all_of(s.begin(), s.end(), [](unsigned char c) { return c > ' ' && c < 127 && c != '"' && c != ',' && c != ';' && c != '\\'; });
}
bool localSite(const std::string& base) {
    const std::string_view v(base);
    constexpr std::string_view here = "http://127.0.0.1:";
    return v.starts_with(here) && v.size() > here.size() && v.size() <= here.size() + 5 && v.find_first_not_of("0123456789", here.size()) == v.npos;
}
bool safeSite(const std::string& base) {
    if (localSite(base)) return true;
    const std::string_view v(base);
    return v.starts_with("https://") && v.size() > 8 && v.size() < 100 &&
           std::all_of(v.begin() + 8, v.end(), [](unsigned char c) { return std::isalnum(c) || c == '.' || c == '-'; });
}
bool safeAsk(const WebAsk& a) {
    return (a.method == "GET" || a.method == "POST") && a.path.size() < 300 && a.path.starts_with('/') &&
           std::all_of(a.path.begin(), a.path.end(), [](unsigned char c) { return std::isalnum(c) || std::string_view("/?&=-_.").find(static_cast<char>(c)) != std::string_view::npos; }) &&
           safeValue(a.session) && safeValue(a.csrf);
}
void keepCookies(const std::string& header, WebAnswer& to) {
    if (std::string v = cookieOf(header, "qwl_session"); !v.empty()) to.session = std::move(v);
    if (std::string v = cookieOf(header, "qwl_csrf"); !v.empty()) to.csrf = std::move(v);
}
}  // namespace

std::string cookieOf(const std::string& header, const std::string& name) {
    const size_t from = header.find_first_not_of(' ');
    if (from == std::string::npos || header.compare(from, name.size() + 1, name + "=") != 0) return "";
    const size_t at = from + name.size() + 1;
    const std::string v = header.substr(at, header.find_first_of("; \r\n", at) - at);
    return safeValue(v) ? v : "";
}

void wipe(std::string& s) {
    s.resize(s.capacity());
    volatile char* p = s.data();
    for (size_t i = 0; i < s.size(); ++i) p[i] = 0;
    s.clear();
}

#ifdef _WIN32
namespace {
struct Handle {
    HINTERNET h = nullptr;
    explicit Handle(HINTERNET x) : h(x) {}
    Handle(const Handle&) = delete;
    Handle& operator=(const Handle&) = delete;
    ~Handle() { if (h) WinHttpCloseHandle(h); }
};
std::wstring wide(const std::string& s) { return {s.begin(), s.end()}; }  // only plain letters come here

struct Site {
    Handle net, host;
    bool tls;
    Site(const std::string& base)
        : net(WinHttpOpen(wide(kAgent).c_str(), localSite(base) ? WINHTTP_ACCESS_TYPE_NO_PROXY : WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_NO_PROXY_NAME, WINHTTP_NO_PROXY_BYPASS, 0)),
          host(net.h ? WinHttpConnect(net.h, localSite(base) ? L"127.0.0.1" : wide(base.substr(8)).c_str(),
                                      localSite(base) ? static_cast<INTERNET_PORT>(std::atoi(base.c_str() + 17)) : INTERNET_DEFAULT_HTTPS_PORT, 0) : nullptr),
          tls(!localSite(base)) {
        if (net.h) WinHttpSetTimeouts(net.h, 5000, 5000, 8000, 8000);
    }
    WebAnswer ask(const WebAsk& a) {
        WebAnswer r;
        if (!host.h) return r;
        const Handle q(WinHttpOpenRequest(host.h, wide(a.method).c_str(), wide(a.path).c_str(), nullptr, WINHTTP_NO_REFERER, WINHTTP_DEFAULT_ACCEPT_TYPES, tls ? WINHTTP_FLAG_SECURE : 0));
        if (!q.h) return r;
        DWORD off = WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION;
        if (!WinHttpSetOption(q.h, WINHTTP_OPTION_DISABLE_FEATURE, &off, sizeof off)) return r;
        std::string head = "Accept: application/json\r\n";
        if (!a.body.empty()) head += "Content-Type: application/json\r\n";
        if (!a.session.empty()) head += "Cookie: qwl_session=" + a.session + "; qwl_csrf=" + a.csrf + "\r\nX-CSRF-Token: " + a.csrf + "\r\n";
        std::wstring lines = wide(head);
        wipe(head);
        const auto size = static_cast<DWORD>(a.body.size());
        const bool sent = WinHttpSendRequest(q.h, lines.c_str(), static_cast<DWORD>(-1), size ? const_cast<char*>(a.body.data()) : nullptr, size, size, 0) && WinHttpReceiveResponse(q.h, nullptr);
        SecureZeroMemory(lines.data(), lines.size() * sizeof(wchar_t));
        if (!sent) return r;
        DWORD status = 0, n = sizeof status;
        if (!WinHttpQueryHeaders(q.h, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_HEADER_NAME_BY_INDEX, &status, &n, WINHTTP_NO_HEADER_INDEX)) return r;
        for (DWORD i = 0;;) {
            wchar_t line[1024];
            DWORD bytes = sizeof line;
            if (!WinHttpQueryHeaders(q.h, WINHTTP_QUERY_SET_COOKIE, WINHTTP_HEADER_NAME_BY_INDEX, line, &bytes, &i)) break;
            std::string plain;
            for (DWORD k = 0; k < bytes / sizeof(wchar_t); ++k) plain += line[k] < 128 ? static_cast<char>(line[k]) : '"';
            keepCookies(plain, r);
        }
        for (char part[8192];;) {
            DWORD got = 0;
            if (!WinHttpReadData(q.h, part, sizeof part, &got)) return {};
            if (!got) break;
            r.body.append(part, got);
            if (r.body.size() > kMost) return {};
        }
        r.status = static_cast<int>(status);
        return r;
    }
};
}  // namespace

Web webSite(const std::string& base, std::function<bool()> stop) {
    if (!safeSite(base)) return [](const WebAsk&) { return WebAnswer{}; };
    return [site = std::make_shared<Site>(base), stop = std::move(stop)](const WebAsk& a) { return stop() || !safeAsk(a) ? WebAnswer{} : site->ask(a); };
}
#else
namespace {
WebAnswer askCurl(const std::string& base, const WebAsk& a, const std::function<bool()>& stop) {
    WebAnswer r;
    int in[2], out[2];
    if (socketpair(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0, in) != 0) return r;
    if (pipe2(out, O_CLOEXEC) != 0) { close(in[0]), close(in[1]); return r; }
    posix_spawn_file_actions_t how;
    posix_spawn_file_actions_init(&how);
    posix_spawn_file_actions_adddup2(&how, in[1], 0);
    posix_spawn_file_actions_adddup2(&how, out[1], 1);
    posix_spawn_file_actions_addopen(&how, 2, "/dev/null", O_WRONLY, 0);
    const char* const args[] = {"curl", "-q", "-K", "-", nullptr};  // -q: not the user's .curlrc, which could write a log
    pid_t pid = 0;
    const bool started = posix_spawnp(&pid, "curl", &how, nullptr, const_cast<char* const*>(args), environ) == 0;
    posix_spawn_file_actions_destroy(&how);
    close(in[1]), close(out[1]);
    if (!started) { close(in[0]), close(out[0]); return r; }
    const auto quoted = [](const std::string& s) {
        std::string q = "\"";
        for (const char c : s) { if (c == '"' || c == '\\') q += '\\'; q += c; }
        return q + "\"\n";
    };
    std::string say = "silent\ninclude\nhttp1.1\nsuppress-connect-headers\nmax-time = 10\nconnect-timeout = 5\nproto = \"" + std::string(localSite(base) ? "=http" : "=https") + "\"\n";
    say += "user-agent = " + quoted(kAgent) + "url = " + quoted(base + a.path) + "request = " + quoted(a.method) + "header = \"Accept: application/json\"\n";
    if (!a.body.empty()) say += "header = \"Content-Type: application/json\"\ndata-raw = " + quoted(a.body);
    if (!a.session.empty()) say += "header = " + quoted("Cookie: qwl_session=" + a.session + "; qwl_csrf=" + a.csrf) + "header = " + quoted("X-CSRF-Token: " + a.csrf);
    for (size_t at = 0; at < say.size();) {
        const ssize_t n = send(in[0], say.data() + at, say.size() - at, MSG_NOSIGNAL);
        if (n <= 0) break;
        at += static_cast<size_t>(n);
    }
    wipe(say);
    close(in[0]);
    std::string all;
    bool good = true;
    const auto end = std::chrono::steady_clock::now() + std::chrono::seconds(12);
    for (char part[8192];;) {
        if (stop() || all.size() > kMost || std::chrono::steady_clock::now() > end) { good = false; break; }
        pollfd p{out[0], POLLIN, 0};
        if (poll(&p, 1, 200) <= 0) continue;
        const ssize_t n = read(out[0], part, sizeof part);
        if (n <= 0) break;
        all.append(part, static_cast<size_t>(n));
    }
    close(out[0]);
    if (!good) kill(pid, SIGKILL);
    int code = 1;
    if (waitpid(pid, &code, 0) != pid || !WIFEXITED(code) || WEXITSTATUS(code) != 0 || !good) return r;
    const size_t body = all.find("\r\n\r\n");
    if (body == std::string::npos || all.compare(0, 5, "HTTP/") != 0) return r;
    r.status = std::atoi(all.c_str() + std::min(all.find(' '), body));
    for (size_t at = all.find("\r\n"); at < body;) {
        const size_t next = all.find("\r\n", at + 2);
        std::string line = all.substr(at + 2, next - at - 2);
        const size_t colon = line.find(':');
        if (colon == 10 && std::equal(line.begin(), line.begin() + 10, "set-cookie", [](unsigned char x, char y) { return std::tolower(x) == y; })) keepCookies(line.substr(11), r);
        at = next;
    }
    r.body = all.substr(body + 4);
    return r;
}
}  // namespace

Web webSite(const std::string& base, std::function<bool()> stop) {
    if (!safeSite(base)) return [](const WebAsk&) { return WebAnswer{}; };
    return [base, stop = std::move(stop)](const WebAsk& a) { return stop() || !safeAsk(a) ? WebAnswer{} : askCurl(base, a, stop); };
}
#endif

}  // namespace qw

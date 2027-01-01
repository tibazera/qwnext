#include "client/updater.h"
#include "fs/vfs.h"

#include <algorithm>
#include <array>
#include <bit>
#include <chrono>
#include <cstdint>
#include <cstdlib>
#include <fstream>
#include <iterator>
#include <sstream>

namespace fs = std::filesystem;

namespace qw {

namespace {
std::string utf8(const fs::path& p) {
    const auto u = p.u8string();
    return {u.begin(), u.end()};
}
std::optional<std::vector<uint8_t>> slurp(const fs::path& p) {
    std::ifstream f(p, std::ios::binary);
    if (!f) return std::nullopt;
    return std::vector<uint8_t>{std::istreambuf_iterator<char>(f), {}};
}
// Windows 10 and later bring both, and so do the Linux desktops; on Windows by their full path, so that one in the game's folder is never run.
std::string tool(const char* name) {
#ifdef _WIN32
    const char* root = std::getenv("SystemRoot");
    return std::string(root ? root : "C:\\Windows") + "\\System32\\" + name + ".exe";
#else
    return name;
#endif
}
constexpr uintmax_t kMostText = 64 << 10, kMostPackage = 1u << 30;
}  // namespace

std::vector<std::string> downloadArgs(const std::string& url, const fs::path& to, const char* seconds, uintmax_t most) {
    std::vector<std::string> a = {tool("curl"), "-fsL", "--retry", "1", "--max-time", seconds, "--max-filesize", std::to_string(most), "-o", utf8(to)};
    if (url.rfind("https://", 0) == 0) a.insert(a.end(), {"--proto", "=https"});  // and no redirect to anything else
    else a.insert(a.end(), {"--proto", "=http,https"});
    a.push_back(url);
    return a;
}

std::optional<Release> parseRelease(const std::string& text) {
    Release r;
    std::istringstream in(text);
    for (std::string l; std::getline(in, l);) {
        if (!l.empty() && l.back() == '\r') l.pop_back();
        const size_t sp = l.find(' ');
        if (sp == std::string::npos) continue;
        const std::string key = l.substr(0, sp), value = l.substr(sp + 1);
        if (key == "version") r.version = value;
        else if (key == "file") r.file = value;
        else if (key == "sha256") r.sha256 = value;
        else if (key == "notes") r.notes = value.substr(0, 200);
        else if (key == "size") r.size = std::strtoull(value.c_str(), nullptr, 10);
    }
    const auto only = [](const std::string& s, const char* set) { return !s.empty() && s.size() <= 64 && s.find_first_not_of(set) == std::string::npos; };
    if (!only(r.version, "0123456789.") || !only(r.file, "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789_-.") || r.file[0] == '.' || r.file[0] == '-' ||
        r.sha256.size() != 64 || !only(r.sha256, "0123456789abcdef"))
        return std::nullopt;
    std::erase_if(r.notes, [](unsigned char c) { return c < ' '; });
    return r;
}

bool newerVersion(const std::string& there, const std::string& here) {
    const auto parts = [](const std::string& s) {
        std::array<unsigned long, 4> n{};
        std::istringstream in(s);
        std::string p;
        for (size_t i = 0; i < n.size() && std::getline(in, p, '.'); i++) n[i] = std::strtoul(p.c_str(), nullptr, 10);
        return n;
    };
    return parts(there) > parts(here);
}

namespace {
void hashBlocks(uint32_t (&h)[8], const std::vector<uint8_t>& m) {  // FIPS 180-4
    static constexpr uint32_t k[64] = {
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74,
        0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d,
        0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e,
        0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5,
        0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2};
    for (size_t at = 0; at < m.size(); at += 64) {
        uint32_t w[64], v[8];
        for (size_t i = 0; i < 16; i++) w[i] = uint32_t{m[at + 4 * i]} << 24 | uint32_t{m[at + 4 * i + 1]} << 16 | uint32_t{m[at + 4 * i + 2]} << 8 | m[at + 4 * i + 3];
        for (size_t i = 16; i < 64; i++)
            w[i] = w[i - 16] + w[i - 7] + (std::rotr(w[i - 15], 7) ^ std::rotr(w[i - 15], 18) ^ w[i - 15] >> 3) + (std::rotr(w[i - 2], 17) ^ std::rotr(w[i - 2], 19) ^ w[i - 2] >> 10);
        std::copy(h, h + 8, v);
        for (size_t i = 0; i < 64; i++) {
            const uint32_t a = v[7] + (std::rotr(v[4], 6) ^ std::rotr(v[4], 11) ^ std::rotr(v[4], 25)) + ((v[4] & v[5]) ^ (~v[4] & v[6])) + k[i] + w[i];
            const uint32_t b = (std::rotr(v[0], 2) ^ std::rotr(v[0], 13) ^ std::rotr(v[0], 22)) + ((v[0] & v[1]) ^ (v[0] & v[2]) ^ (v[1] & v[2]));
            std::copy_backward(v, v + 7, v + 8);
            v[4] += a;
            v[0] = a + b;
        }
        for (size_t i = 0; i < 8; i++) h[i] += v[i];
    }
}

std::string hashStream(std::istream& stream, const std::atomic<bool>* stop = nullptr) {
    uint32_t h[8] = {0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19};
    std::vector<uint8_t> buffer(1 << 20);
    uint64_t size = 0;
    while (stream.read(reinterpret_cast<char*>(buffer.data()), buffer.size())) {
        if (stop && *stop) return {};
        hashBlocks(h, buffer);
        size += buffer.size();
    }
    if (!stream.eof() || stream.bad()) return {};
    buffer.resize(static_cast<size_t>(stream.gcount()));
    size += buffer.size();
    buffer.push_back(0x80);
    while (buffer.size() % 64 != 56) buffer.push_back(0);
    for (int i = 7; i >= 0; i--) buffer.push_back(static_cast<uint8_t>(size * 8 >> (8 * i)));
    hashBlocks(h, buffer);
    std::string out;
    for (const uint32_t x : h)
        for (int i = 28; i >= 0; i -= 4) out += "0123456789abcdef"[x >> i & 15];
    return out;
}
}  // namespace

std::string sha256(const std::vector<uint8_t>& bytes) {
    std::istringstream stream(std::string(bytes.begin(), bytes.end()));
    return hashStream(stream);
}

bool installFiles(const fs::path& from, const fs::path& to, std::string& err) {
    struct Done { fs::path file; bool had; };
    std::vector<Done> done;
    const auto aside = [](fs::path p) { return p += ".old"; };
    std::error_code ec;
    std::vector<fs::path> files;
    for (fs::recursive_directory_iterator it(from, ec), end; !ec && it != end; it.increment(ec))
        if (it->is_regular_file()) files.push_back(it->path().lexically_relative(from));
    if (ec || files.empty()) { err = "the package cannot be read"; return false; }
    for (const fs::path& rel : files) {
        if (const auto s = rel.parent_path().generic_string(); s == "qwnext/configs" || s.rfind("qwnext/configs/", 0) == 0) continue;  // the player's
        const fs::path target = to / rel;
        fs::create_directories(target.parent_path(), ec);
        const bool had = fs::exists(target, ec);
        ec.clear();
        if (had) {
            fs::remove(aside(target), ec);
            fs::rename(target, aside(target), ec);
        }
        if (!ec) {
            done.push_back({target, had});
            fs::copy_file(from / rel, target, ec);
        }
        if (!ec) continue;
        err = "cannot write " + utf8(target) + ": " + ec.message();
        for (auto d = done.rbegin(); d != done.rend(); ++d) {
            std::error_code back;
            fs::remove(d->file, back);
            if (d->had) fs::rename(aside(d->file), d->file, back);
        }
        return false;
    }
    return true;
}

void removeOld(const fs::path& program) {
    std::error_code ec;
    const auto drop = [](const fs::directory_entry& f) {
        std::error_code e;
        if (f.path().extension() == ".old" && f.is_regular_file(e)) fs::remove(f.path(), e);
    };
    for (const char* f : {"qwnext.exe.old", "qwnext.x86_64.old", "SDL3.dll.old", "LEIAME.txt.old", "README.txt.old", "qwnext/LEIAME.txt.old"}) fs::remove(program / f, ec);
    for (const char* dir : {"ui", "server"})
        for (fs::recursive_directory_iterator it(program / "qwnext" / dir, ec), end; !ec && it != end; it.increment(ec)) drop(*it);
}

Updater::Updater(fs::path program, std::string url, std::string here, Run run)
    : program_(std::move(program)), work_(program_ / "qwnext" / "update"), url_(std::move(url)), here_(std::move(here)), run_(std::move(run)) {}

void Updater::check() {
    if (state_ == State::Checking || state_ == State::Fetching || state_ == State::Ready) return;
    state_ = State::Checking;
    job_ = std::async(std::launch::async, [this]() -> std::string {
        std::error_code ec;
        fs::remove_all(work_, ec);
        fs::create_directories(work_, ec);
        const fs::path list = work_ / kReleaseList;
        if (!run_(downloadArgs(url_ + kReleaseList, list, "20", kMostText)))
            return "no answer about new versions";
        const auto text = slurp(list);
        const auto r = text ? parseRelease({text->begin(), text->end()}) : std::nullopt;
        if (!r) return "the answer about new versions makes no sense";
        release_ = *r;
        return "";
    });
}

void Updater::fetch() {
    if (state_ != State::Found) return;
    state_ = State::Fetching;
    job_ = std::async(std::launch::async, [this]() -> std::string {
        const fs::path zip = work_ / "package.zip", out = work_ / "new";
        if (!run_(downloadArgs(url_ + release_.file, zip, "900", kMostPackage)))
            return "the download of " + release_.version + " did not end well";
        std::ifstream stream(zip, std::ios::binary);
        if (hashStream(stream) != release_.sha256) return "the download of " + release_.version + " is not what was announced; nothing was changed";
        stream.close();
        std::error_code ec;
        fs::remove_all(out, ec);
        fs::create_directories(out, ec);
        if (!run_({tool("tar"), "-xf", utf8(zip), "-C", utf8(out), "--strip-components", "1"}) || !fs::is_regular_file(out / kProgram, ec) || !fs::is_directory(out / "qwnext" / "ui", ec))
            return "the package of " + release_.version + " cannot be opened";
        return "";
    });
}

Updater::State Updater::poll() {
    if (!job_.valid() || job_.wait_for(std::chrono::seconds(0)) != std::future_status::ready) return state_;
    error_ = job_.get();
    if (!error_.empty()) state_ = State::Failed;
    else if (state_ == State::Fetching) state_ = State::Ready;
    else state_ = newerVersion(release_.version, here_) || (again_ && release_.version == here_) ? State::Found : State::Current, again_ = false;
    std::error_code ec;
    if (state_ == State::Failed || state_ == State::Current) fs::remove_all(work_, ec);
    return state_;
}

int Updater::progress() const {
    std::error_code ec;
    const auto here = release_.size ? fs::file_size(work_ / "package.zip", ec) : 0;
    return !release_.size ? -1 : ec ? 0 : static_cast<int>(std::min<uintmax_t>(here * 100 / release_.size, 100));
}

bool Updater::install(std::string& err) {
    if (state_ != State::Ready) { err = "nothing to install"; return false; }
    const bool ok = installFiles(work_ / "new", program_, err);
    std::error_code ec;
    fs::remove_all(work_, ec);
    state_ = ok ? State::Current : State::Failed;
    if (!ok) error_ = err;
    return ok;
}

ArtDownload::ArtDownload(fs::path own, std::string url, Run run, std::vector<ArtPack> packs)
    : own_(std::move(own)), work_(own_ / (std::string(kArtFolder) + ".download")), url_(std::move(url)), run_(std::move(run)), packs_(std::move(packs)) {}

bool ArtDownload::has(const ArtPack& pack) const {
    std::error_code ec;
    return fs::file_size(own_ / kArtFolder / pack.name, ec) == pack.size && !ec;
}

bool ArtDownload::installed() const {
    return std::all_of(packs_.begin(), packs_.end(), [&](const ArtPack& p) { return has(p); });
}

bool ArtDownload::some() const {
    return std::any_of(packs_.begin(), packs_.end(), [&](const ArtPack& p) { return has(p); });
}

uintmax_t ArtDownload::missing() const {
    uintmax_t n = 0;
    for (const ArtPack& p : packs_) n += has(p) ? 0 : p.size;
    return n;
}

void ArtDownload::start(bool check) {
    if (job_.valid() || (installed() && !check)) return;
    stop_ = false;
    state_ = State::Downloading;
    job_ = std::async(std::launch::async, [this, check] { return download(check); });
}

void ArtDownload::pause() {
    stop_ = true;
}

ArtDownload::State ArtDownload::poll() {
    if (job_.valid() && job_.wait_for(std::chrono::seconds(0)) == std::future_status::ready)
        state_ = job_.get();
    return state_;
}

int ArtDownload::progress() const {  // of what is not installed yet
    uintmax_t total = 0, received = 0;
    for (const ArtPack& pack : packs_) {
        if (has(pack)) continue;
        total += pack.size;
        std::error_code ec;
        auto bytes = fs::file_size(work_ / pack.name, ec);
        if (ec) bytes = fs::file_size(work_ / (std::string(pack.name) + ".part"), ec);
        if (!ec) received += std::min(bytes, pack.size);
    }
    return total ? static_cast<int>(100 * received / total) : 100;
}

ArtDownload::State ArtDownload::download(bool check) {
    std::error_code ec;
    fs::create_directories(work_, ec);
    if (ec) return State::Failed;
    const auto digest = [&](const fs::path& file) {
        std::ifstream stream(file, std::ios::binary);
        return hashStream(stream, &stop_);
    };
    for (const ArtPack& pack : packs_) {
        if (stop_) return State::Paused;
        if (has(pack)) {
            if (!check) continue;
            const bool good = digest(own_ / kArtFolder / pack.name) == pack.sha256;
            if (stop_) return State::Paused;
            if (good) continue;
            fs::remove(own_ / kArtFolder / pack.name, ec);  // right size, wrong bytes: only a new copy helps
            if (ec) return State::Failed;
        }
        const auto zip = work_ / pack.name;
        const auto part = work_ / (std::string(pack.name) + ".part");
        const auto here = [&](const fs::path& p) { std::error_code e; const auto n = fs::file_size(p, e); return e ? uintmax_t{0} : n; };
        if (here(zip) == pack.size) continue;
        for (int idle = 0; here(part) != pack.size;) {  // a line that drops goes on from where it was, while something still comes
            const uintmax_t before = here(part);
            auto args = downloadArgs(url_ + pack.name, part, "0", pack.size);
            args.insert(args.end() - 1, {"--continue-at", "-", "--speed-limit", "1024", "--speed-time", "60"});
            const bool ok = run_(args, stop_);
            if (stop_) return State::Paused;
            if (here(part) == pack.size) break;
            if (here(part) > pack.size) fs::remove(part, ec);
            if (ok || (idle = here(part) > before ? 0 : idle + 1) >= 3) return State::Failed;
        }
        if (stop_) return State::Paused;
        const auto found = digest(part);
        if (stop_) return State::Paused;
        if (found != pack.sha256) {
            fs::remove(part, ec);
            return State::Failed;
        }
        fs::rename(part, zip, ec);
        if (ec) return State::Failed;
    }
    if (stop_) return State::Paused;
    fs::create_directories(own_ / kArtFolder, ec);
    if (ec) return State::Failed;
    for (const ArtPack& pack : packs_) {
        const fs::path from = work_ / pack.name;
        if (!fs::exists(from)) continue;
        fs::rename(from, own_ / kArtFolder / pack.name, ec);
        if (ec) return State::Failed;
    }
    fs::remove_all(work_, ec);
    return installed() ? State::Ready : State::Failed;
}

}  // namespace qw

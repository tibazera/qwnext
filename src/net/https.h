// Short questions to a site, the answer in memory: what goes along (a password, a session) never touches a file, a command line
// or a log. Windows: WinHTTP, one connection kept open. Linux: curl, which takes everything by its standard input.
#pragma once
#include <functional>
#include <memory>
#include <string>

namespace qw {

struct WebAsk {
    std::string method, path, body;     // path: "/api/...", body: JSON, "" for none
    std::string session, csrf;          // the cookies, "" for none
};
struct WebAnswer {
    int status = 0;                     // 0: no answer
    std::string body, session, csrf;    // the cookies that came, "" when none did
};
using Web = std::function<WebAnswer(const WebAsk&)>;

// To "https://HOST", or "http://127.0.0.1:PORT" for tests: any other is refused. Redirections are not followed, so that the
// session goes nowhere else. Waits up to some 10 s; for a thread of its own. `stop` true: gives up as soon as it can.
Web webSite(const std::string& base, std::function<bool()> stop);

// The value of cookie `name` in a Set-Cookie header's text, "" when it is not that one or holds anything odd.
std::string cookieOf(const std::string& header, const std::string& name);
void wipe(std::string& secret);  // its memory too

}  // namespace qw

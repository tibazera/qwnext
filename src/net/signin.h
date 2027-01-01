// Signing in through the browser (RFC 8252 with RFC 7636): the site sends the browser back to a door of ours, on this computer only,
// with a code that is good for us alone.
#pragma once
#include <functional>
#include <string>

namespace qw {

std::string randomText();                          // 32 random bytes as base64url; "" when the system gives none
std::string challengeOf(const std::string& verifier);  // base64url of its SHA-256

// The value of `key` in "/path?a=1&b=2", with %XX undone; "" when it is not there.
std::string queryValue(const std::string& target, const std::string& key);

class SignInDoor {  // a listener at 127.0.0.1, on a free port
public:
    SignInDoor();
    ~SignInDoor();
    SignInDoor(const SignInDoor&) = delete;
    SignInDoor& operator=(const SignInDoor&) = delete;
    int port() const { return port_; }  // 0: it did not open
    struct Result { std::string code, error; };  // error: the site's word, "timeout", or "" when stopped
    // Until the browser comes to /callback with our state; anybody else is turned away and the wait goes on.
    Result wait(const std::string& state, const std::function<bool()>& stop, double seconds);
private:
    long long s_ = -1;
    int port_ = 0;
};

}  // namespace qw

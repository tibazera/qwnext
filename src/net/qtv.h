// A game watched over QTV: a proxy sends the server's MVD over TCP, some seconds late. The text before it is the protocol of
// qtvprox and MVDSV ("QTV", "SOURCE: 4"; answered by "QTVSV 1", "BEGIN: name"), as ezQuake's qtvplay speaks it.
// A password never travels: the proxy sends a challenge and gets a hash of both (SHA3-512, or MD4 for an old one).
#pragma once

#include <atomic>
#include <cstdint>
#include <memory>
#include <mutex>
#include <optional>
#include <string>
#include <vector>

namespace qw {

struct QtvAddress {
    std::string stream, host;  // "4" and "qtv.example.net:28000"; an empty stream is the proxy's first
    static std::optional<QtvAddress> parse(const std::string& text);  // [STREAM@]HOST[:PORT]
};

// The answer of a proxy, up to the empty line. Nothing while it is incomplete; error is empty when the stream follows at `rest`.
struct QtvAnswer {
    std::string error;
    size_t rest = 0;
    std::string auth, challenge;  // it wants a password: how, and what to mix it with
    std::string reply(const std::string& password) const;  // what proves the password; empty when we do not speak `auth`
    static std::optional<QtvAnswer> read(const std::vector<uint8_t>& got);
};

class QtvStream {
public:
    QtvStream(const QtvAddress& to, const std::string& name, const std::string& password = "");
    explicit QtvStream(std::vector<uint8_t> all) { line_->got = std::move(all); line_->over = true; }  // no network: these bytes and no more (tests)
    ~QtvStream();
    QtvStream(const QtvStream&) = delete;
    QtvStream& operator=(const QtvStream&) = delete;

    void take(std::vector<uint8_t>& into);  // appends what has arrived since the last call
    void tell(const std::string& command);  // to the proxy: say TEXT (who watches), say_game TEXT (who plays too)
    bool over();                            // the connection ended; what it sent before may still be there to take
    std::string error();                    // why, when it was not a plain end

private:
    struct Line {  // shared with the thread, which is left alone at the end: it may be waiting for a slow DNS
        std::mutex mutex;
        std::vector<uint8_t> got;
        std::string out;  // still to be sent
        std::string error;
        bool over = false;
        std::atomic<bool> stop{false};
    };
    static void run(Line& line, const QtvAddress& to, std::string name, const std::string& password);
    std::shared_ptr<Line> line_ = std::make_shared<Line>();
};

}  // namespace qw

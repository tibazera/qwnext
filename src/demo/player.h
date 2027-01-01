// Plays a QWD or an MVD, packed (.mvdz) or not (by extension) in demo time: advance(dt) feeds every record up to the clock into the svc parser.
#pragma once
#include "client/chatfilter.h"
#include <future>
#include <memory>
#include <optional>
#include <set>
#include <string>
#include <utility>
#include <vector>
#include "demo/item_clock.h"
#include "demo/qwd.h"
#include "net/qtv.h"
#include "proto/svc.h"

namespace qw {

// The content of a gzip file (demo sites serve .mvd files that are one); anything else, or a damaged one, comes back as it was.
std::vector<uint8_t> gunzip(std::vector<uint8_t> file);

class DemoPlayer {
public:
    explicit DemoPlayer(const std::string& path);
    DemoPlayer(std::unique_ptr<QtvStream> stream, double buffer);  // a game going on: plays `buffer` seconds behind what has arrived
    bool live() const { return stream_ != nullptr; }
    void tell(const std::string& command) { if (stream_) stream_->tell(command); }  // live: chat to the proxy
    double ahead() const { return tailTime_ - clock_; }  // live: seconds that have arrived and are still to be shown
    bool ok() const { return error_.empty(); }
    const std::string& error() const { return error_; }  // file or parse failure, with the reason

    // An MVD is read and unpacked on another thread (60 ms). True until that is over; advance and length would wait for it.
    bool arriving() const { return loading_.valid() && loading_.wait_for(std::chrono::seconds(0)) != std::future_status::ready; }

    // Moves the demo clock by dt seconds (ignored while paused) and parses what is due. False on error.
    bool advance(double dt);
    void setPaused(bool p) { paused_ = p; }
    bool paused() const { return paused_; }
    int marks() const { return marks_; }  // moments marked in the recording (//demomark) so far
    bool finished() const { return finished_; }  // end of file or the EndOfDemo disconnect
    double time() const { return clock_; }       // seconds since the first record
    const SvcParser& parser() const { return *parser_; }
    void watch(int slot) { parser_->watch(slot); }  // MVD: whose stats parser().stats are
    double nextTime() const;                     // clock value at which the next record is due; time() when unknown
    std::vector<ServerPrint> takePrints() { return std::exchange(prints_, {}); }  // chat and deaths since the last call
    double length();  // seconds of the whole recording, read from its records the first time it is asked
    const ItemClock& items() const { return items_; }
    int serverdataCount() const { return serverdatas_; }  // bumps on every svc_serverdata (map change)

private:
    bool feed(const QwdRecord& rec);
    void listen();  // parser_ and what it tells us
    bool hear(double dt);  // live: takes what arrived and moves the clock
    std::unique_ptr<QtvStream> stream_;
    double buffer_ = 1, tailTime_ = 0;
    size_t tail_ = 0;     // live: end and time of the last whole record in mvdData_
    bool over_ = false;    // live: nothing more will arrive
    bool filling_ = true;  // live: the clock waits for buffer_ seconds
    bool qtvMatch_ = false;  // Standby alone can also mean someone joined before the match
    bool advanceMvd();  // MVD: the whole file is in mvdData_; records up to clock_
    bool mvd_ = false;
    struct Loaded { std::vector<uint8_t> demo; std::string error; };
    void land() {
        if (!loading_.valid()) return;
        Loaded l = loading_.get();
        mvdData_ = std::move(l.demo);
        if (!l.error.empty()) error_ = "cannot open this .mvdz: " + l.error;
    }
    std::future<Loaded> loading_;
    std::vector<uint8_t> mvdData_;
    size_t mvdPos_ = 0;
    double mvdTime_ = 0;  // time of the last record read (MVD times are milliseconds since the previous record)
    int mvdSeq_ = 0;      // frame number: a new one each time the record time moves (ezQuake CL_PeekDemoTime)
    std::vector<ServerPrint> prints_;
    std::set<std::string> printed_;  // those of the moment printTime_
    double printTime_ = -1;
    int marks_ = 0;
    ItemClock items_;
    QwdReader reader_;
    std::unique_ptr<SvcParser> parser_;
    std::optional<QwdRecord> pending_;  // next record, read ahead to know its time
    std::string error_, path_;
    double length_ = -1;
    double clock_ = 0;
    float start_ = -1;
    int outgoing_ = 0, serverdatas_ = 0;
    float view_[3] = {0, 0, 0};  // where the recorder looked (dem_cmd): the server never sends a player its own angles
    bool paused_ = false, finished_ = false;
};

}  // namespace qw

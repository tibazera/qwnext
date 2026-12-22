#include "demo/player.h"

#include <cstring>

namespace qw {

DemoPlayer::DemoPlayer(const std::string& path) : reader_(path) {
    SvcEvents ev;
    ev.serverdata = [this] { ++serverdatas_; };
    ev.disconnect = [this](const std::string&) { finished_ = true; };
    parser_ = std::make_unique<SvcParser>(ev);
    if (!reader_.ok()) error_ = "cannot open " + path;
}

bool DemoPlayer::feed(const QwdRecord& rec) {
    if (rec.type == 0) { ++outgoing_; return true; }
    if (rec.type == 2) { outgoing_ = rec.outgoing; return true; }
    if (rec.data.size() < 8) return true;
    int32_t seq;
    std::memcpy(&seq, rec.data.data(), 4);
    MsgReader r(rec.data.data() + 8, rec.data.size() - 8);
    if (seq == -1) {  // connectionless: ezQuake writes the EndOfDemo disconnect this way
        if (rec.data.size() > 4 && rec.data[4] == svc_disconnect) finished_ = true;
        return true;
    }
    try {
        parser_->now = rec.time - start_;  // the record's own time: advance() may feed many records at once
        parser_->parse(r, seq & 0x7fffffff, outgoing_);
    } catch (const std::exception& e) {
        error_ = std::string("demo parse error at ") + std::to_string(clock_) + " s: " + e.what();
        return false;
    }
    return true;
}

bool DemoPlayer::advance(double dt) {
    if (!ok()) return false;
    if (finished_) return true;
    if (!paused_) clock_ += dt;
    for (;;) {
        if (!pending_) {
            QwdRecord rec;
            if (!reader_.next(rec)) {
                if (!reader_.error().empty()) { error_ = reader_.error(); return false; }
                finished_ = true;
                return true;
            }
            if (start_ < 0) start_ = rec.time;
            pending_ = std::move(rec);
        }
        if (pending_->time - start_ > clock_) return true;
        QwdRecord rec = std::move(*pending_);
        pending_.reset();
        if (!feed(rec)) return false;
        if (finished_) return true;
    }
}

}  // namespace qw

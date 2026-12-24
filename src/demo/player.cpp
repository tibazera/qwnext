#include "demo/player.h"

#include <cctype>
#include <cstring>
#include <fstream>
#include <iterator>

namespace qw {

DemoPlayer::DemoPlayer(const std::string& path) : reader_(path) {
    SvcEvents ev;
    ev.serverdata = [this] { ++serverdatas_; };
    ev.disconnect = [this](const std::string&) { finished_ = true; };
    parser_ = std::make_unique<SvcParser>(ev);
    if (!reader_.ok()) { error_ = "cannot open " + path; return; }
    std::string ext = path.size() >= 4 ? path.substr(path.size() - 4) : "";
    for (char& c : ext) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    if (ext == ".mvd") {
        std::ifstream f(utf8Path(path), std::ios::binary);
        mvdData_.assign(std::istreambuf_iterator<char>(f), {});
        mvd_ = parser_->mvd = true;
        // Extensions MVDSV enables in demos that change nothing we decode: PEXT2_PRYDONCURSOR (client move only),
        // MVD_PEXT1_HIGHLAGTELEPORT (client movement) and MVD_PEXT1_HIDDEN_MESSAGES (dem_multiple to nobody, skipped).
        parser_->announced.fte2 |= 0x1;
        parser_->announced.mvd1 |= 0x2 | 0x20;
    }
}

bool DemoPlayer::advanceMvd() {
    // Records: time byte (ms since the previous record), type byte (low 3 bits; the rest is the player for dem_single
    // and dem_stats), then dem_multiple: 4-byte player mask; dem_read and the directed types: 4-byte length + data;
    // dem_set: two 4-byte sequence numbers. Directed messages are all parsed (a spectator of everyone), except
    // dem_multiple to nobody: hidden data (MVD_PEXT1_HIDDEN_MESSAGES) in another format.
    enum { dem_cmd, dem_read, dem_set, dem_multiple, dem_single, dem_stats, dem_all };
    auto i32 = [&](size_t at) {
        uint32_t v;
        std::memcpy(&v, mvdData_.data() + at, 4);
        return v;
    };
    for (;;) {
        if (mvdPos_ >= mvdData_.size()) { finished_ = true; return true; }
        const double t = mvdTime_ + mvdData_[mvdPos_] * 0.001;
        if (t > clock_) return true;
        if (mvdPos_ + 2 > mvdData_.size()) { finished_ = true; return true; }
        if (t != mvdTime_ || mvdSeq_ == 0) ++mvdSeq_;
        mvdTime_ = t;
        const int type = mvdData_[mvdPos_ + 1] & 7;
        size_t at = mvdPos_ + 2;
        bool hidden = false;
        if (type == dem_set) {
            if (at + 8 > mvdData_.size()) { finished_ = true; return true; }
            mvdPos_ = at + 8;
            continue;
        }
        if (type == dem_multiple) {
            if (at + 4 > mvdData_.size()) { finished_ = true; return true; }
            hidden = i32(at) == 0;
            at += 4;
        } else if (type != dem_read && type != dem_single && type != dem_stats && type != dem_all) {
            error_ = "corrupt MVD: record type " + std::to_string(type) + " at byte " + std::to_string(mvdPos_);
            return false;
        }
        if (at + 4 > mvdData_.size()) { finished_ = true; return true; }
        const uint32_t len = i32(at);
        at += 4;
        if (len > 65536 || at + len > mvdData_.size()) {
            if (at + len > mvdData_.size() && len <= 65536) { finished_ = true; return true; }  // cut short: a live recording
            error_ = "corrupt MVD: message of " + std::to_string(len) + " bytes at byte " + std::to_string(mvdPos_);
            return false;
        }
        mvdPos_ = at + len;
        if (hidden || !len) continue;
        try {
            MsgReader r(mvdData_.data() + at, len);
            parser_->now = mvdTime_;
            parser_->parse(r, mvdSeq_, mvdSeq_);
        } catch (const std::exception& e) {
            error_ = std::string("demo parse error at ") + std::to_string(clock_) + " s: " + e.what();
            return false;
        }
        if (finished_) return true;
    }
}

bool DemoPlayer::feed(const QwdRecord& rec) {
    if (rec.type == 0) {
        ++outgoing_;
        if (rec.data.size() >= 36) std::memcpy(view_, rec.data.data() + 24, sizeof view_);
        return true;
    }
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
        if (!parser_->spectator) std::memcpy(parser_->playerStates[parser_->playernum].viewangles, view_, sizeof view_);
    } catch (const std::exception& e) {
        error_ = std::string("demo parse error at ") + std::to_string(clock_) + " s: " + e.what();
        return false;
    }
    return true;
}

double DemoPlayer::nextTime() const {
    if (mvd_) return mvdPos_ < mvdData_.size() ? mvdTime_ + mvdData_[mvdPos_] * 0.001 : clock_;
    return pending_ ? static_cast<double>(pending_->time - start_) : clock_;
}

bool DemoPlayer::advance(double dt) {
    if (!ok()) return false;
    if (finished_) return true;
    if (!paused_) clock_ += dt;
    if (mvd_) return advanceMvd();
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

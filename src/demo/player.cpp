#include "demo/player.h"

#include "client/script.h"
#include "demo/mvdz.h"

#include <algorithm>
#include <cctype>
#include <chrono>
#include <cstring>
#include <fstream>
#include <iterator>

#include <stb_image.h>  // its inflate

namespace qw {

std::vector<uint8_t> gunzip(std::vector<uint8_t> f) {
    if (f.size() < 18 || f[0] != 0x1f || f[1] != 0x8b || f[2] != 8) return f;
    size_t at = 10;
    const uint8_t flags = f[3];
    if (flags & 4) at += 2 + (f[10] | size_t{f[11]} << 8);                                      // extra field
    for (int text : {8, 16}) if (flags & text) { while (at < f.size() && f[at]) at++; at++; }  // name, comment
    if (flags & 2) at += 2;                                                                     // header checksum
    uint32_t size;
    std::memcpy(&size, f.data() + f.size() - 4, 4);
    if (at + 8 > f.size() || !size || size > 1u << 30 || size / 1100 > f.size()) return f;  // deflate shrinks 1032 times at most
    std::vector<uint8_t> out(size);
    const int n = stbi_zlib_decode_noheader_buffer(reinterpret_cast<char*>(out.data()), static_cast<int>(size),
                                                   reinterpret_cast<const char*>(f.data() + at), static_cast<int>(f.size() - at - 8));
    return n == static_cast<int>(size) ? out : f;
}

void DemoPlayer::listen() {
    SvcEvents ev;
    ev.serverdata = [this] { ++serverdatas_; items_.clear(); };
    ev.stufftext = [this](const std::string& s) {  // the commands of a recording that say something about the match
        if (s.rfind("fullserverinfo ", 0) == 0) parser_->setServerinfo(s.substr(15, s.find_last_not_of("\r\n") - 14));
        else if (s.rfind("//demomark", 0) == 0) marks_++;
        else if (s.rfind("//qul ", 0) == 0) parser_->readQtvUser(s);
        else if (s.rfind("//wps ", 0) == 0) parser_->readWeaponStats(s);
        else if (s.rfind("//ktx ", 0) == 0) items_.read(s, *parser_, parser_->now);
    };
    ev.disconnect = [this](const std::string&) { finished_ = true; };
    ev.print = [this](int level, const std::string& s) {
        const std::string t = printLine(level, s);
        if (mvdTime_ != printTime_) printed_.clear();
        printTime_ = mvdTime_;
        if (t.empty() || prints_.size() >= 256) return;
        if (mvd_ && !printed_.insert(t).second) return;  // an MVD keeps a copy of a team message for each player who got it
        prints_.push_back({level, t});
    };
    parser_ = std::make_unique<SvcParser>(ev);
    parser_->announced.fte |= kFteCsqc;  // whoever recorded may have had them: what they carry is skipped
    parser_->announced.mvd1 |= kMvdEzcsqc;
}

// Extensions MVDSV enables in demos that change nothing we decode: PEXT2_PRYDONCURSOR (client move only), VOICECHAT (skipped),
// MVD_PEXT1_HIGHLAGTELEPORT (client movement) and MVD_PEXT1_HIDDEN_MESSAGES (dem_multiple to nobody: SvcParser::readHidden).
static void asMvd(SvcParser& p) {
    p.mvd = true;
    p.announced.fte2 |= 0x1 | 0x2;
    p.announced.mvd1 |= 0x2 | 0x20;
}

DemoPlayer::DemoPlayer(std::unique_ptr<QtvStream> stream, double buffer) : stream_(std::move(stream)), buffer_(buffer), reader_("") {
    listen();
    mvd_ = true;
    asMvd(*parser_);
}

bool DemoPlayer::hear(double dt) {
    if (mvdPos_ > 1024 * 1024) {  // what has been played
        mvdData_.erase(mvdData_.begin(), mvdData_.begin() + static_cast<std::ptrdiff_t>(mvdPos_));
        tail_ -= mvdPos_;
        mvdPos_ = 0;
    }
    const bool over = over_ = stream_->over();  // before take(): nothing can arrive after it
    stream_->take(mvdData_);
    for (;;) {  // whole records only: advanceMvd takes a piece of one for the end of a file
        if (tail_ + 2 > mvdData_.size()) break;
        const int type = mvdData_[tail_ + 1] & 7;
        size_t at = tail_ + 2;
        if (type == 2) at += 8;
        else {
            if (type == 3) at += 4;
            if (at + 4 > mvdData_.size()) break;
            uint32_t len;
            std::memcpy(&len, mvdData_.data() + at, 4);
            if (type < 1 || type > 6 || len > 65536) { error_ = "the QTV sent something that is not a game"; return false; }
            at += 4 + len;
        }
        if (at > mvdData_.size()) break;
        tailTime_ += mvdData_[tail_] * 0.001;
        tail_ = at;
    }
    if (over && !stream_->error().empty() && mvdPos_ >= tail_) { error_ = stream_->error(); return false; }
    if (paused_) return true;
    if (filling_ && ahead() < buffer_ && !over) return true;
    filling_ = false;
    // The two clocks drift apart, and a pause leaves a pile: a little faster or slower keeps the distance, and nobody notices 5%.
    const double off = ahead() - buffer_;
    clock_ += dt * (over ? 1 : off > 5 ? 4 : 1 + std::clamp(off * 0.1, -0.05, 0.05));
    if (clock_ >= tailTime_) clock_ = tailTime_, filling_ = !over;  // ran dry
    return true;
}

DemoPlayer::DemoPlayer(const std::string& path) : reader_(path), path_(path) {
    listen();
    if (!reader_.ok()) { error_ = "cannot open " + path; return; }
    std::string ext = path.substr(std::min(path.size(), path.find_last_of('.')));
    for (char& c : ext) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
    if (ext == ".mvd" || ext == ".mvdz") {
        loading_ = std::async(std::launch::async, [path]() -> Loaded {
            std::ifstream f(utf8Path(path), std::ios::binary | std::ios::ate);
            std::vector<uint8_t> all(static_cast<size_t>(std::max<std::streamoff>(f.tellg(), 0)));  // in one read: byte by byte took 20 ms
            f.seekg(0).read(reinterpret_cast<char*>(all.data()), static_cast<std::streamsize>(all.size()));
            Loaded l;
            if (isMvdz(all)) l.demo = unpackMvdz(all, l.error);
            else l.demo = gunzip(std::move(all));
            return l;
        });
        mvd_ = true;
        asMvd(*parser_);
    }
}

double DemoPlayer::length() {
    if (stream_) return tailTime_;
    if (length_ >= 0) return length_;
    length_ = 0;
    land();
    if (mvd_) {  // the records as advanceMvd reads them
        for (size_t at = 0; at + 2 <= mvdData_.size();) {
            length_ += mvdData_[at] * 0.001;
            const int type = mvdData_[at + 1] & 7;
            at += 2;
            if (type == 2) { at += 8; continue; }
            if (type == 3) at += 4;
            if (type < 1 || type > 6 || at + 4 > mvdData_.size()) break;
            uint32_t len;
            std::memcpy(&len, mvdData_.data() + at, 4);
            if (len > 65536) break;
            at += 4 + len;
        }
        return length_;
    }
    QwdReader all(path_);
    QwdRecord rec;
    float first = -1;
    while (all.next(rec)) {
        if (first < 0) first = rec.time;
        length_ = rec.time - first;
    }
    return length_;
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
        if (stream_ && mvdPos_ >= tail_) { finished_ = over_; return true; }
        if (mvdPos_ >= mvdData_.size()) { finished_ = true; return true; }
        const double t = mvdTime_ + mvdData_[mvdPos_] * 0.001;
        if (t > clock_) return true;
        if (mvdPos_ + 2 > mvdData_.size()) { finished_ = true; return true; }
        if (t != mvdTime_ || mvdSeq_ == 0) ++mvdSeq_;
        mvdTime_ = t;
        const int type = mvdData_[mvdPos_ + 1] & 7, who = mvdData_[mvdPos_ + 1] >> 3;
        size_t at = mvdPos_ + 2;
        bool hidden = false;
        uint32_t to = 0xffffffff;  // the players it went to
        if (type == dem_set) {
            if (at + 8 > mvdData_.size()) { finished_ = true; return true; }
            mvdPos_ = at + 8;
            continue;
        }
        if (type == dem_multiple) {
            if (at + 4 > mvdData_.size()) { finished_ = true; return true; }
            to = i32(at);
            hidden = to == 0;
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
        if (hidden) {
            parser_->now = mvdTime_;
            parser_->readHidden(mvdData_.data() + at, len);
        }
        if (hidden || !len) continue;
        try {
            MsgReader r(mvdData_.data() + at, len);
            parser_->now = mvdTime_;
            if (type == dem_single) to = 1u << who;
            const int eye = parser_->watched();
            parser_->forOthers = (type == dem_single || type == dem_multiple) && eye >= 0 && !(to >> eye & 1);  // CL_ReadDemoMessage
            parser_->statsOf = type == dem_stats ? who : -1;
            parser_->parse(r, mvdSeq_, mvdSeq_);
            if (stream_) {
                const auto it = parser_->serverinfo.find("status");
                const std::string status = it == parser_->serverinfo.end() ? "" : lowerName(it->second);
                if (status.ends_with("min left") || status.ends_with("sec left") || status == "overtime") qtvMatch_ = true;
                if (parser_->intermission || (qtvMatch_ && status == "standby")) finished_ = true;
            }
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
    land();
    if (!ok()) return false;
    if (stream_) return hear(dt) && advanceMvd();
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

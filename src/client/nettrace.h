// The last seconds of the connection, packet by packet, and what they mean. No I/O. Drawn by ui/netgraph.cpp.
#pragma once
#include <algorithm>
#include <array>
#include <cmath>
#include <cstdint>

namespace qw {

struct NetSample {
    // The server numbers each answer after our newest packet. A number that never comes was lost on the way, or two of our
    // packets reached the server together and got one answer: nobody can tell which from here, so it is only "skipped".
    // Choked: the server says that it held it back, for our rate.
    enum Kind : uint8_t { Answer, Skipped, Choked } kind = Answer;
    float ping = 0, gap = 0;  // ms from our move to its answer; since the answer before
    double at = 0;
};

struct NetSummary {
    float ping = 0, least = 0, most = 0;
    float jitter = 0;  // how much the ping changes from one answer to the next, on average
    float worstGap = 0, silence = 0;  // ms: the longest wait between two answers; since the last one
    float skipped = 0, choked = 0;    // % of the answers
    float packetsIn = 0, packetsOut = 0, bytesIn = 0, bytesOut = 0;  // a second
};

class NetTrace {
public:
    static constexpr size_t kSize = 256;  // over three seconds
    void came(float ping, int bytes, int skipped, int choked, double now) {
        skipped = std::clamp(skipped, 0, 32);
        for (int k = 0; k < skipped; k++) push({k < choked ? NetSample::Choked : NetSample::Skipped, 0, 0, now});
        push({NetSample::Answer, ping, last_ > 0 ? static_cast<float>((now - last_) * 1000) : 0, now});
        last_ = now;
        in_.add(bytes, now);
    }
    void sent(int bytes, double now) { out_.add(bytes, now); }
    size_t size() const { return std::min(count_, kSize); }
    const NetSample& operator[](size_t back) const { return ring_[(count_ - 1 - back) % kSize]; }  // 0 = the newest

    NetSummary summary(double now) const {  // of the last two seconds
        NetSummary s;
        int answers = 0, skips = 0, chokes = 0, steps = 0;
        double sum = 0, moved = 0;
        float before = 0;
        for (size_t k = 0; k < size() && now - (*this)[k].at < 2; k++) {
            const NetSample& p = (*this)[k];
            if (p.kind != NetSample::Answer) { ++(p.kind == NetSample::Choked ? chokes : skips); continue; }
            s.least = answers ? std::min(s.least, p.ping) : p.ping;
            s.most = std::max(s.most, p.ping);
            s.worstGap = std::max(s.worstGap, p.gap);
            if (answers) moved += std::fabs(p.ping - before), ++steps;
            before = p.ping;
            sum += p.ping;
            ++answers;
        }
        if (answers) s.ping = static_cast<float>(sum / answers);
        if (steps) s.jitter = static_cast<float>(moved / steps);
        if (const int all = answers + skips + chokes) s.skipped = 100.0f * static_cast<float>(skips) / static_cast<float>(all), s.choked = 100.0f * static_cast<float>(chokes) / static_cast<float>(all);
        s.silence = last_ > 0 ? static_cast<float>((now - last_) * 1000) : 0;
        in_.read(now, s.packetsIn, s.bytesIn);
        out_.read(now, s.packetsOut, s.bytesOut);
        return s;
    }

private:
    struct Flow {  // what passed in this second and in the one before
        double since = -1;
        int packets = 0, bytes = 0, lastPackets = 0, lastBytes = 0;
        void add(int n, double now) {
            if (now - since >= 1) {
                const bool next = since >= 0 && now - since < 2;
                lastPackets = next ? packets : 0, lastBytes = next ? bytes : 0;
                packets = bytes = 0;
                since = now;
            }
            ++packets, bytes += n;
        }
        void read(double now, float& p, float& b) const {
            if (now - since < 2.5) p = static_cast<float>(lastPackets), b = static_cast<float>(lastBytes);
        }
    };
    void push(const NetSample& s) { ring_[count_++ % kSize] = s; }
    std::array<NetSample, kSize> ring_{};
    size_t count_ = 0;
    double last_ = 0;
    Flow in_, out_;
};

enum class NetVerdict { Good, Silent, Choked, Skipping, Unsteady, Far };
// The worst thing about the connection, the first that a player should look at.
inline NetVerdict judge(const NetSummary& s) {
    if (s.silence > 250) return NetVerdict::Silent;
    if (s.choked >= 2) return NetVerdict::Choked;
    if (s.skipped >= 3) return NetVerdict::Skipping;
    if (s.jitter >= 4 || s.worstGap >= 60) return NetVerdict::Unsteady;
    if (s.ping >= 100) return NetVerdict::Far;
    return NetVerdict::Good;
}

}  // namespace qw

#include "net/netchan.h"

namespace qw {

bool Netchan::queueReliable(const std::vector<uint8_t>& command) {
    if (command.empty() || command.size() > kMaxMsgLen) return false;
    pending_.push_back(command);
    return true;
}

std::vector<uint8_t> Netchan::transmit(const std::vector<uint8_t>& unreliable) {
    bool sendReliable = incomingAcknowledged_ > lastReliableSequence_ &&
                        incomingReliableAcknowledged_ != reliableSequence_;

    if (reliableBuf_.empty() && !pending_.empty()) {
        size_t used = 0;
        while (used < pending_.size() && reliableBuf_.size() + pending_[used].size() <= kMaxMsgLen) {
            reliableBuf_.insert(reliableBuf_.end(), pending_[used].begin(), pending_[used].end());
            ++used;
        }
        pending_.erase(pending_.begin(), pending_.begin() + static_cast<long>(used));
        reliableSequence_ ^= 1;
        sendReliable = true;
    }

    MsgWriter w;
    w.s32(static_cast<int32_t>(static_cast<uint32_t>(outgoingSequence_) | (sendReliable ? 0x80000000u : 0)));
    w.s32(static_cast<int32_t>(static_cast<uint32_t>(incomingSequence_) |
                               (static_cast<uint32_t>(incomingReliableSequence_) << 31)));
    w.s16(static_cast<int16_t>(qport_));
    ++outgoingSequence_;

    if (sendReliable) {
        w.raw(reliableBuf_.data(), reliableBuf_.size());
        lastReliableSequence_ = outgoingSequence_;
    }
    if (w.size() + unreliable.size() <= kMaxMsgLen + 10) w.raw(unreliable.data(), unreliable.size());
    return std::move(w.buf);
}

bool Netchan::process(const uint8_t* pkt, size_t len, size_t& payloadOffset) {
    if (len < 8) return false;
    MsgReader r(pkt, len);
    uint32_t seq = static_cast<uint32_t>(r.s32());
    uint32_t ack = static_cast<uint32_t>(r.s32());
    int reliableMessage = static_cast<int>(seq >> 31);
    int reliableAck = static_cast<int>(ack >> 31);
    int s = static_cast<int>(seq & 0x7fffffff);
    int a = static_cast<int>(ack & 0x7fffffff);

    if (s <= incomingSequence_) return false;
    dropped_ = s - (incomingSequence_ + 1);

    if (reliableAck == reliableSequence_) reliableBuf_.clear();

    incomingSequence_ = s;
    incomingAcknowledged_ = a;
    incomingReliableAcknowledged_ = reliableAck;
    if (reliableMessage) incomingReliableSequence_ ^= 1;

    payloadOffset = 8;
    return true;
}

}  // namespace qw

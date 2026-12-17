// QuakeWorld netchan (client side): sequencing, one reliable message in flight, qport.
#pragma once
#include <cstdint>
#include <vector>

#include "proto/msg.h"

namespace qw {

class Netchan {
public:
    explicit Netchan(uint16_t qport) : qport_(qport) {}

    // Queues one whole reliable command (e.g. clc_stringcmd + text). Commands are
    // never split across packets. Returns false if it can never fit.
    bool queueReliable(const std::vector<uint8_t>& command);

    // Builds one outgoing packet. `unreliable` is appended if it fits.
    std::vector<uint8_t> transmit(const std::vector<uint8_t>& unreliable);

    // Checks the header of an incoming in-band packet. Returns false for a
    // duplicate or out-of-order packet, which must be dropped. On success,
    // `payloadOffset` is where the server message starts.
    bool process(const uint8_t* pkt, size_t len, size_t& payloadOffset);

    int outgoingSequence() const { return outgoingSequence_; }
    int incomingSequence() const { return incomingSequence_; }
    int incomingAcknowledged() const { return incomingAcknowledged_; }
    int dropped() const { return dropped_; }

    static constexpr size_t kMaxMsgLen = 1450;

private:
    uint16_t qport_;
    int outgoingSequence_ = 1;
    int incomingSequence_ = 0;
    int incomingAcknowledged_ = 0;
    int incomingReliableAcknowledged_ = 0;
    int incomingReliableSequence_ = 0;
    int reliableSequence_ = 0;
    int lastReliableSequence_ = 0;
    int dropped_ = 0;
    std::vector<uint8_t> reliableBuf_;
    std::vector<std::vector<uint8_t>> pending_;
};

}  // namespace qw

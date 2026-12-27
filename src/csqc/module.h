// The server's client-side module while it runs: its entities, and what it reads from the server's messages.
// Behaviour follows ezQuake's src/csqc_client.c (GPLv2+). SvcParser calls it; a fault turns the module off for good.
#pragma once
#include <functional>
#include <map>
#include <string>
#include <vector>

#include "csqc/vm.h"
#include "proto/svc.h"

namespace qw::csqc {

class Module : public GameStream {
public:
    // Throws VmError when the file is not a sane module.
    explicit Module(const std::vector<uint8_t>& file);

    Vm& vm() { return vm_; }
    bool start();  // CSQC_Init and CSQC_WorldLoaded; false when the module failed
    bool ok() const { return error_.empty(); }
    const std::string& error() const { return error_; }
    std::function<void(const std::string&)> onError;  // once: tell the server to stop the stream

    // One record of svc_fte_csqcentities: the module reads the payload. False when it cannot be read (no such callback, a
    // fault): without a length the rest of the packet is lost.
    bool updateEntity(int number, MsgReader& r) override;
    void removeEntity(int number) override;
    bool event(MsgReader& r) override;       // svc_fte_cgamepacket; same meaning of the result
    bool tempEntity(MsgReader& r) override;  // true: the module took it; false: nothing was read
    bool turned(const float angles[3]) override;
    int entityOf(int number) const { auto it = numbers_.find(number); return it == numbers_.end() ? 0 : it->second; }

    // Runs a callback the module may not have; false when it has none or it failed.
    bool run(int function, int argc = 0);

private:
    bool read(int function, int argc, MsgReader& r);
    void context(int entity, int number);

    Vm vm_;
    MsgReader* in_ = nullptr;  // only while a message is being read
    bool shortRead_ = false;
    std::map<int, int> numbers_;  // the server's entity number, ours
    std::string error_;
    int self_, entnum_, spawn_, update_, remove_, event_, temp_;
};

}  // namespace qw::csqc

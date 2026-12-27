// The f_ questions of the chat (f_version, f_system, f_modified, f_ruleset, f_server) and our answers, in colour.
// Every answer says QWNext and experimental: nothing here pretends to be another client or a certified one.
#pragma once
#include <string>

namespace qw {

// "f_version", or with a number or two after it ("f_version 123"), as ezQuake accepts; "" = the line asks nothing.
std::string fRequest(const std::string& chat);

struct FFacts {
    std::string build, platform;             // f_version
    std::string cpu, gpu;                    // f_system
    int ramMb = 0;
    bool weapons = false, items = false, players = false, world = false, skins = false;  // f_modified: what does not look as Quake's
    std::string ruleset, server, version;
};
// What to say, without the "say"; "" = no answer to that question.
std::string fReply(const std::string& request, const FFacts& f);
std::string cpuName();

}  // namespace qw

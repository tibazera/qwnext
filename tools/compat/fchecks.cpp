// Deterministic C++ reference adapter: no Quake data or machine-dependent facts.
#include "client/fchecks.h"
#include <iostream>

int main() {
    qw::FFacts facts;
    facts.version = "0.1.6";
    facts.build = "reference";
    facts.platform = "Windows";
    for (const char* input : {"f_version", "f_version 123", "f_versionevil", "hello", "f_ruleset"}) {
        facts.ruleset = "default";
        const auto request = qw::fRequest(input);
        const auto reply = qw::fReply(request, facts);
        std::cout << input << '\t' << (request.empty() ? "-" : request)
                  << '\t' << (reply.empty() ? "-" : reply) << '\n';
    }
}

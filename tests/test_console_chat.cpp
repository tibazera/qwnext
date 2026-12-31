#include "client/console.h"
#include <cassert>

int main() {
    const auto known=[](const std::string& s) { return s=="say" || s=="ready" || s=="fov" || s=="myalias"; };
    assert(qw::Console::isChat("ola pessoal",2,known));
    assert(qw::Console::isChat("ola; quit",2,known));
    assert(qw::Console::isChat("https://quake.world",2,known));
    assert(!qw::Console::isChat("fov 110",2,known));
    assert(!qw::Console::isChat("READY",2,known));
    assert(!qw::Console::isChat("myalias",2,known));
    assert(!qw::Console::isChat(" /botcmd addbot",2,known));
    assert(!qw::Console::isChat("\\ready",2,known));
    assert(!qw::Console::isChat("// comment",2,known));
    assert(!qw::Console::isChat(" \t",2,known));
    assert(!qw::Console::isChat("ola",0,known));
    assert(qw::Console::isChat("ready",1,known));
}

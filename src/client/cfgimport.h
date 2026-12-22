// ezQuake config.cfg import (docs/decisoes-pendentes.md, item 4; names in docs/estudos/nomes-comandos.md).
// Translates the variables QWNext has into its own console lines; the client shows the report and runs the
// lines only when asked ("importcfg FILE apply"). SDL- and UI-free.
#pragma once

#include <string>
#include <vector>

namespace qw {

struct CfgImport {
    std::vector<std::string> commands;  // QWNext console lines, in file order (colours last)
    std::vector<std::string> notes;     // values changed on the way ("fov 150 -> 130")
    int binds = 0, aliases = 0, execs = 0;  // not imported yet: no input system, no alias scripts
    std::vector<std::string> ignored;   // other variable names, file order, no repeats
};

CfgImport importEzCfg(const std::string& text);

}  // namespace qw

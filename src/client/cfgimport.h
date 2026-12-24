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
    int aliases = 0;            // among the commands
    int binds = 0, execs = 0;   // binds to commands that QWNext does not know (imported all the same: the server may know them), and other files (not read)
    std::vector<std::string> ignored;   // other variable names, file order, no repeats
};

// known: the QWNext console commands; a bind whose every command starts with one of them is imported.
CfgImport importEzCfg(const std::string& text, const std::vector<std::string>& known = {});

}  // namespace qw

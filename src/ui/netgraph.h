// r_netgraph: the connection on screen, one bar for each answer of the server and the numbers behind them.
#pragma once
#include <functional>
#include <string>

#include "client/nettrace.h"
#include "render/renderer.h"
#include "ui/font.h"

namespace qw {

struct NetGraphExtra {  // what the session does not know
    float fps = 0, worstFrame = 0;  // frames a second; ms of the slowest one
    float sendWait = 0;             // ms that our moves wait past their time
    int serverLoss = 0;             // % that the server counts for us (the scoreboard's)
};
// mode 1: the graph and one line; 2: every number. corner: 0 bottom right, 1 bottom left, 2 top right, 3 top left.
void drawNetGraph(Overlay& o, const Font& font, const NetTrace& trace, const NetSummary& s, const NetGraphExtra& extra, int mode, int corner,
                  float scale, int width, int height, const std::function<std::string(const std::string&)>& translate);

}  // namespace qw

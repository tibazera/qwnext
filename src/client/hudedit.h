// The HUD editor (hud_editor): whole pieces with plain names, moved and resized with the mouse. Everything becomes the
// cvars of the elements (client/ezhud.h), so what it makes is an ordinary HUD. Coordinates in 2D units. No I/O.
#pragma once
#include <map>
#include <string>
#include <utility>
#include <vector>

#include "client/ezhud.h"

namespace qw {

struct HudPiece {  // what a player calls one thing: all seven weapons are one piece
    std::string id, label, about, group;  // in English, for the menu's table; about: what it shows, in a sentence
    std::vector<std::string> elements;
    int looks = 0;  // how many values of _style are worth choosing, 0 = no choice
};
const std::vector<HudPiece>& hudPieces();

class HudEdit {
public:
    using Changes = std::vector<std::pair<std::string, std::string>>;  // cvars and their new values
    enum class Act { None, Move, Size, Area };
    std::vector<std::string> selected;  // ids
    std::string hover;
    Act act = Act::None;
    std::vector<float> guideX, guideY;  // lines that what is being moved has stuck to
    HudBox area;                        // the rectangle that selects, while act is Area

    std::string at(const EzHud& hud, float x, float y) const;  // the piece there, "" = none
    static HudBox box(const EzHud& hud, const std::string& id);  // around its elements on screen; w 0 = it is not there
    HudBox box(const EzHud& hud) const;                          // around all that is selected
    static bool shown(const EzHud& hud, const std::string& id);
    bool has(const std::string& id) const;
    int corner(const EzHud& hud, float x, float y, float reach) const;  // of the selection: 0 to 3, -1 = none there

    void press(const EzHud& hud, float x, float y, bool add, float reach);
    // free: nothing sticks. The layout must be made again (EzHud::build) before the next call.
    Changes drag(const EzHud& hud, float x, float y, int w, int h, bool free);
    Changes release(const EzHud& hud, int w, int h);  // what hung on an area of the screen gets the nearest side of it
    void settle() { act = Act::Move, went_ = true; }  // as if the mouse had moved it: release() ties it to the screen
    Changes nudge(const EzHud& hud, int dx, int dy) const;
    Changes resize(const EzHud& hud, double by) const;
    Changes put(const EzHud& hud, int column, int row, int w, int h) const;  // 0 to 2 each: one of nine places
    Changes show(const EzHud& hud, const std::string& id, bool on, int w, int h) const;
    Changes cycle(const EzHud& hud, const std::string& what, int by) const;  // look, back (ground), round (corners) or clear (see through)
    std::string value(const EzHud& hud, const std::string& what) const;      // of the above and of size, as text; "" = it has none
    Changes reset(const EzHud& hud) const;

private:
    std::vector<std::string> elements() const;
    Changes moved(const EzHud& hud, const std::vector<std::string>& all, double dx, double dy, bool fromStart) const;
    Changes anchored(const EzHud& hud, const std::vector<std::string>& all, const HudBox& by, int w, int h) const;
    Changes scaled(const EzHud& hud, double x, double y, bool fromStart) const;
    std::map<std::string, std::string> start_;  // cvars as they were at the press
    HudBox from_;
    float fromX_ = 0, fromY_ = 0;
    std::vector<std::string> before_;  // selected before the area
    bool went_ = false;
};

}  // namespace qw

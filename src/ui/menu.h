// Main menu (M2 A5, D13: modern layout, no classic Quake menu). One text field (server address or .qwd path)
// and a column of buttons. SDL-free: the client feeds it clicks and text, the menu returns actions.
#pragma once
#include <string>
#include <vector>

#include "render/renderer.h"
#include "ui/font.h"

namespace qw {

class Menu {
public:
    enum class Action { None, Open, Resume, Quit, Refresh, ToggleFullscreen, ToggleHud, ToggleVsync, FovDown, FovUp, TeamColor, EnemyColor, ScaleDown, ScaleUp };  // Refresh: server list (RmlUi menu only)
    bool open = true;
    std::string input;   // the text field: host:port or a path to a .qwd
    std::string status;  // last error or hint, shown under the field
    bool canResume = false;
    bool inServer = false, watches = false;  // in a game on a server, playing or as a spectator
    bool unsaved = false;  // the settings differ from the file
    bool quitAsked = false;  // Quit was pressed once and waits to be pressed again

    // Rebuilds the menu geometry for a width x height target and remembers the button rectangles.
    void build(Overlay& o, const Font& f, int width, int height);
    Action click(float x, float y) const;  // in pixels, same space as build()
    void hover(float x, float y);
    void typed(const std::string& utf8) { if (input.size() < 256) input += utf8; }
    void backspace();
    // Centre of the button for an action, from the last build(); false if not shown (UI selftest clicks it).
    bool buttonCentre(Action a, float& x, float& y) const;

private:
    struct Button { std::string label; Action action; float x, y, w, h; };
    std::vector<Button> buttons_;
    int hover_ = -1;
};

}  // namespace qw

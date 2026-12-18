// The client's screens as RmlUi documents (D3): ui/rml/menu.rml and ui/rml/hud.rml, bound to qw::Menu and
// qw::HudState through data models. SDL-free: the client forwards pointer positions and clicks.
#pragma once

#include <memory>
#include <string>

#include "render/renderer.h"
#include "net/browser.h"
#include "ui/hud.h"
#include "ui/menu.h"

namespace qw {

class Screens {
public:
    // uiDir: the folder holding rml/ and rcss/. Returns nullptr and fills err on failure.
    static std::unique_ptr<Screens> create(Renderer& r, const std::string& uiDir, const std::string& font, int width, int height,
                                           std::string& err);
    ~Screens();
    void resize(int width, int height);
    // Pushes the state into the documents and draws the visible ones into `out`.
    // servers/browsing: the Servidores page (cards sorted by players, then ping).
    void frame(Menu& menu, const HudState* hud, const std::vector<ServerInfo>& servers, bool browsing, Overlay& out);
    const std::string& page() const;
    void setPage(const std::string& page);
    // After click() returned Open from a server card: the address chosen ("" when the Open came from the field).
    std::string takeChosen();
    void hover(float x, float y);
    void wheel(float dy);  // SDL wheel units, positive = away from the user
    Menu::Action click(float x, float y);  // pixels; the action of the button hit, if any
    bool buttonCentre(Menu::Action a, float& x, float& y);
    bool cardCentre(float& x, float& y);  // the first server card (browse selftest)

private:
    Screens() = default;
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

}  // namespace qw

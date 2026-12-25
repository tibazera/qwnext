// Draws the quads of the element HUD (client/ezhud.h) into the overlay, and the editor over them.
#pragma once
#include <cstdint>
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <utility>
#include <vector>

#include "client/ezhud.h"
#include "render/renderer.h"
#include "ui/font.h"
#include "world/picture.h"

namespace qw {

class HudPainter {
public:
    using Files = std::function<std::optional<Picture>(const std::string&)>;  // a picture by name, "#" = the charset
    HudPainter(Renderer& r, Files files) : r_(r), files_(std::move(files)) {}
    ~HudPainter() { reload(); }
    HudPainter(const HudPainter&) = delete;
    HudPainter& operator=(const HudPainter&) = delete;
    void reload();  // other pictures or another charset from now on
    void forget(const std::string& name);  // a picture that will not be asked for again
    void draw(Overlay& o, const std::vector<HudQuad>& quads, float scale);  // scale: pixels of a 2D unit
    std::pair<uint32_t, uint32_t> size(const std::string& name);  // of a picture, 0 = there is none

private:
    const std::optional<Picture>& picture(const std::string& name);
    int texture(const std::string& name, uint32_t want);  // of about `want` pixels: what is much larger would flicker
    Renderer& r_;
    Files files_;
    std::map<std::string, std::optional<Picture>> pictures_;  // premultiplied; nothing = there is none
    std::map<std::pair<std::string, uint32_t>, int> textures_;
};

// The editor's own parts: outlines, the list of elements and the help. Sizes in pixels of the window.
struct HudPanel {
    bool left = false;  // the list is on this side
    // The row under the pointer: its element, and whether the pointer is on the box that shows and hides it.
    static constexpr int kColumns = 2;
    std::string row(const EzHud& hud, int w, int h, float x, float y, bool& box) const;
    bool over(const EzHud& hud, int w, int h, float x, float y) const;
    void draw(Overlay& o, const Font& font, const EzHud& hud, const HudEdit& edit, const std::string& hover, float scale, int w, int h, bool english) const;
};

}  // namespace qw

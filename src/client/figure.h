// The player's own body, standing and turning on the Home page: drawn into the 2D overlay, so it needs no map and no
// renderer of its own. Files are read on another thread.
#pragma once
#include <cmath>
#include <array>
#include <future>
#include <optional>
#include <string>

#include "fs/vfs.h"
#include "client/assets.h"
#include "render/renderer.h"
#include "world/mdl.h"
#include "world/picture.h"

namespace qw {

struct FigureLook {
    Assets::NewArt art;
    int colors = 0;      // colorPair
    std::string skin;    // skins/NAME, for Quake's own body
    std::string weapon;  // w_rock2 and so on, in the hands
    std::string model;   // instead of all that, one model of ours that does not move: "quaddama", the logo
    bool operator==(const FigureLook&) const = default;
};

struct FigurePart {
    MdlModel model;  // only the frames of standing still, welded
    Picture picture;
};
struct FigureBody {
    std::vector<FigurePart> parts;       // the body, and what it holds
    size_t stands = 1;                   // frames in each
    float dark = 0.30f;                  // the light where no lamp reaches
    float low = 0, high = 1, reach = 1;  // z of the feet and of the head, and the widest it gets while turning
};

// The menu's word (axe, sg, ssg, ng, sng, gl, rl, lg) as the model held by a player; rl for anything else.
std::string figureWeapon(const std::string& word);

// Files only: may run on any thread.
std::optional<FigureBody> loadFigure(const Vfs& vfs, Renderer& r, const FigureLook& look);

// Appends it in the box x, y, w, h (pixels); one texture for each part; turn in degrees, 0 faces the viewer.
void drawFigure(Overlay& out, const FigureBody& body, const std::vector<int>& textures, float x, float y, float w, float h, float turn, double time);

// The turn of the logo: once around for each 360 of P, slow while it faces the viewer and quick past its edge.
inline float logoTurn(float p) {
    const float a = p * 3.14159265f / 180;
    return p - (0.3f * std::sin(a) + 0.2f * std::sin(2 * a)) * 180 / 3.14159265f;
}

class Figure {
public:
    // Loads anew when the look changes; the old one stands there until the new one is ready.
    bool loading() const { return coming_.valid(); }
    bool ready() const { return body_.has_value(); }
    void refresh() { look_.reset(); }
    void draw(Overlay& out, const Vfs& vfs, Renderer& r, const FigureLook& look, float x, float y, float w, float h, bool turning, double time);
private:
    std::optional<FigureLook> look_;
    std::optional<FigureBody> body_;
    std::future<std::optional<FigureBody>> coming_;
    std::vector<int> textures_;
    double angle_ = 25, last_ = 0;
};

}  // namespace qw

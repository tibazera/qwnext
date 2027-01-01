// The player's own body, standing and turning on the Home page: drawn into the 2D overlay, so it needs no map and no
// renderer of its own. Files are read on another thread.
#pragma once
#include <algorithm>
#include <array>
#include <cmath>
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

// Where the head looks, in degrees from where the body faces: to its left, and down.
struct Gaze {
    float left = 0, down = 0;
};
inline constexpr float kNeck[3] = {-4, 0, 17.5f};  // of Quake's own player, whose bones ours have
inline float ramp(float v, float from, float to) {
    const float t = std::clamp((v - from) / (to - from), 0.0f, 1.0f);
    return t * t * (3 - 2 * t);
}

// How much of the gaze a place of the player's body takes: all of it in the head, none below the neck or in what hangs on the back.
inline float headShare(const float at[3]) {
    return ramp(at[2], 17, 19.5f) * (1 - ramp(std::hypot(at[0] + 3.3f, at[1]), 4.6f, 6));
}

// Turns a place of the body and its normal on the neck.
inline void turnHead(const Gaze& gaze, float at[3], float normal[3]) {
    const float share = headShare(at) * 3.14159265f / 180;
    if (share <= 0) return;
    const float cy = std::cos(gaze.left * share), sy = std::sin(gaze.left * share), cp = std::cos(gaze.down * share), sp = std::sin(gaze.down * share);
    const auto turn = [&](float v[3]) {
        const float x = v[0] * cp + v[2] * sp, z = v[2] * cp - v[0] * sp;  // nods first, then turns
        v[0] = x * cy - v[1] * sy, v[1] = x * sy + v[1] * cy, v[2] = z;
    };
    for (int k = 0; k < 3; k++) at[k] -= kNeck[k];
    turn(at);
    for (int k = 0; k < 3; k++) at[k] += kNeck[k];
    turn(normal);
}

// Appends it in the box x, y, w, h (pixels); one texture for each part; turn in degrees, 0 faces the viewer.
void drawFigure(Overlay& out, const FigureBody& body, const std::vector<int>& textures, float x, float y, float w, float h, float turn, double time, const Gaze& gaze = {});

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
    // Stands, and follows a place of the screen with his head, and a little with the body.
    void lookAt(float px, float py) { target_ = {px, py}; }
    void lookAhead() { target_.reset(); }
    bool settled() const { return !target_ || arrived_; }  // his eyes are on it
private:
    std::optional<FigureLook> look_;
    std::optional<FigureBody> body_;
    std::future<std::optional<FigureBody>> coming_;
    std::vector<int> textures_;
    double angle_ = 25, last_ = 0;
    std::optional<std::array<float, 2>> target_;
    std::array<float, 2> seen_{};  // where the pointer was, and since when it has not moved
    double still_ = 0;
    bool arrived_ = false;
    float yaw_ = 0, pitch_ = 0, body_yaw_ = kRest;  // degrees on the screen: right, down; each on its way to where it should be
    static constexpr float kRest = 25;
};

}  // namespace qw

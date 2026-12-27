// A speed jump run seen again, in four parts: through the player's eyes (the 3D picture, not drawn here), from above,
// the keys, and the mouse. Draws into the overlay only.
#pragma once
#include <array>
#include <functional>
#include <optional>
#include <string>
#include <vector>

#include "client/minimap.h"
#include "client/race.h"
#include "render/renderer.h"
#include "ui/font.h"

namespace qw {

class RaceView {
public:
    // other: the run to compare with, the record of that course, or the second time if this is the record.
    RaceView(RaceRun run, std::optional<RaceRun> other, const MiniMapShape& map);
    const RaceRun& run() const { return run_; }
    float length() const { return run_.steps.empty() ? 0 : run_.steps.back().t; }

    float t = 0, rate = 1;  // where it is, seconds; how fast it goes
    bool paused = false;
    void advance(float seconds);  // of the clock on the wall
    void seek(float to);
    void jump(int by);  // to the next (1) or the previous (-1) take-off, a little before it

    using Translate = std::function<std::string(const std::string&)>;
    void draw(Overlay& o, const Font& font, const Font& big, int width, int height, const Translate& t) const;

private:
    struct Box { float x, y, w, h; };
    void eyes(Overlay& o, const Font& font, const Font& big, const Box& b, float u, const Translate& t) const;
    void above(Overlay& o, const Font& font, const Font& big, const Box& b, float u, const Translate& t) const;
    void keys(Overlay& o, const Font& font, const Font& big, const Box& b, float u, const Translate& t) const;
    void mouse(Overlay& o, const Font& font, const Box& b, float u, const Translate& t) const;
    RaceRun run_;
    std::optional<RaceRun> other_;
    std::vector<RaceJump> jumps_, theirs_;
    std::vector<float> yaw_;  // of each step, without the leap from 360 to 0
    struct Floor { std::array<std::array<float, 2>, 3> p; };
    std::vector<Floor> floors_;  // what can be stood on near the way
};

// The green line of a guide, and its arrows. project: to pixels, says the depth.
using RaceProject = std::function<float(const float*, float&, float&)>;
void drawRaceGuide(Overlay& o, const Font& font, int width, int height, float u, const RaceGuide& guide, const RaceProject& project);

// The speed at each jump up to t, one under the other, against theirs (or nullptr) called whose; right: its right edge.
void drawJumpSpeeds(Overlay& o, const Font& font, float right, float top, float u, const std::vector<RaceJump>& jumps, const std::vector<RaceJump>* theirs, const std::string& whose,
                    float t, size_t rows, const RaceView::Translate& tr);

// One line in a box, for what the player has to know now; x: its middle.
void drawNotice(Overlay& o, const Font& font, float x, float top, float u, const std::string& text);

}  // namespace qw

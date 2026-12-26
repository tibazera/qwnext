// The map as a small translucent model seen from above (viewer_map): one picture per map, and where a place of the map falls on it.
#pragma once
#include <array>
#include <cstdint>
#include <string>
#include <vector>

#include "world/bsp.h"

namespace qw {

struct MiniMapShape {  // what the picture is made of, copied out of the map so that another thread can draw it
    struct Tri { std::array<float, 3> p[3]; std::array<float, 3> normal; int liquid; };  // liquid: 0 none, 1 water, 2 slime, 3 lava, 4 teleporter
    std::vector<Tri> tris;
    std::vector<std::array<float, 6>> lines;  // worldCreases
};
MiniMapShape miniMapShape(const BspWorld& w);

struct MiniMapView {
    float yaw = 0, tilt = 1.5707963f;  // radians; a tilt of a quarter turn looks straight down
    float mid[2] = {0, 0}, scale = 1;  // of the turned map, so that all of it fits in 0..1
    std::array<float, 2> at(const float p[3]) const;  // 0..1 across and down the picture
    float turn(float yawDegrees) const;               // degrees clockwise from up, on the picture, of someone looking that way
};
MiniMapView miniMapView(const MiniMapShape& s, bool tilted, float turn = 0, float lean = 0);  // turn, lean: degrees more than the usual view of the tilted one

Picture drawMiniMap(const MiniMapShape& s, const MiniMapView& v, uint32_t size);
// Where people were, over that picture: clear, then blue, green, yellow and red where they were most.
Picture heatMap(const MiniMapView& v, const std::vector<std::array<float, 3>>& places, uint32_t size);
Picture miniMapCone(uint32_t size, float half = 42);  // what a player sees: white, fading, pointing up from the middle; half its angle, 180 = a round glow

}  // namespace qw

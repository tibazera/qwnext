// Packs every face's lightmap into one atlas, grey or in colour, and rewrites the vertex lightmap coords to atlas UVs.
#pragma once
#include <array>
#include <cstdint>
#include <string>
#include <vector>
#include "world/bsp.h"

namespace qw {

struct LightmapAtlas {
    uint32_t size = 0;            // square, power of two
    uint32_t channels = 1;        // 1: grey; 4: the light of the map has colours, RGB and then the grey
    std::vector<uint8_t> pixels;  // size*size*channels, luxels as in Quake: 128 = normal light, 255 = twice (shader: texel * lm * 2)
    std::vector<std::array<uint16_t, 2>> facePos;  // atlas origin per face (lmW == 0: unused)
};

// Quake lightstyle string ("m", "mmnmmommommnonmmonqnmmo", ...) to the 0..~2.0 scale at time t (10 steps a second).
// "m" is 1.0. An empty string means 1.0.
float lightstyleScale(const std::string& pattern, double t);

// Builds the atlas. styleScale[i] is the current scale of lightstyle i (0..63). Returns size 0 if the faces do not
// fit in a 4096 atlas. On success every lightmapped vertex's lm becomes a 0..1 atlas UV.
LightmapAtlas buildLightmapAtlas(BspWorld& world, const std::array<float, 64>& styleScale);

// Recomposes the luxels for new style scales without moving anything (lightstyle animation).
// With `old`, only the faces whose styles changed since are done. Returns the rows [first, last) that were written.
std::pair<uint32_t, uint32_t> updateLightmapAtlas(LightmapAtlas& atlas, const BspWorld& world, const std::array<float, 64>& styleScale,
                                                  const std::array<float, 64>* old = nullptr);

// R_LightPoint: the light of the floor under a point, 1 = normal. Triangles of model 0 by 128-unit column, seen from above.
class FloorLight {
public:
    FloorLight() = default;
    explicit FloorLight(const BspWorld& w);  // after buildLightmapAtlas, for the lightmap coordinates
    float at(const LightmapAtlas& a, const float* p) const;  // 1 in a map without lights, 0 with nothing below
private:
    struct Tri { float p[3][3], lm[3][2]; };
    std::vector<Tri> tris_;
    std::vector<std::vector<uint32_t>> cells_;
    int x0_ = 0, y0_ = 0, w_ = 0, h_ = 0;
};

}  // namespace qw

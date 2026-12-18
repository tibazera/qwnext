// Packs every face's lightmap into one greyscale atlas and rewrites the vertex lightmap coords to atlas UVs.
#pragma once
#include <array>
#include <cstdint>
#include <string>
#include <vector>
#include "world/bsp.h"

namespace qw {

struct LightmapAtlas {
    uint32_t size = 0;            // square, power of two
    std::vector<uint8_t> pixels;  // size*size luxels as in Quake: 128 = normal light, 255 = twice (shader: texel * lm * 2)
    std::vector<std::array<uint16_t, 2>> facePos;  // atlas origin per face (lmW == 0: unused)
};

// Quake lightstyle string ("m", "mmnmmommommnonmmonqnmmo", ...) to the 0..~2.0 scale at time t (10 steps a second).
// "m" is 1.0. An empty string means 1.0.
float lightstyleScale(const std::string& pattern, double t);

// Builds the atlas. styleScale[i] is the current scale of lightstyle i (0..63). Returns size 0 if the faces do not
// fit in a 4096 atlas. On success every lightmapped vertex's lm becomes a 0..1 atlas UV.
LightmapAtlas buildLightmapAtlas(BspWorld& world, const std::array<float, 64>& styleScale);

// Recomposes the luxels for new style scales without moving anything (lightstyle animation).
void updateLightmapAtlas(LightmapAtlas& atlas, const BspWorld& world, const std::array<float, 64>& styleScale);

}  // namespace qw

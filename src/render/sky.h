// QWNext sky (r_sky3d): what sky.frag gets from the CPU. See docs/modulos/render.md, "Céu com volume".
#pragma once
#include <array>
#include <cstdint>
#include <string>
#include <vector>
#include "world/bsp.h"

namespace qw {

// A cube of noise, kSkyNoise texels a side and two bytes each, that repeats in every direction. r: heaped cloud shapes,
// g: frayed edges. Every value is as common as any other, so a threshold of 1 - x leaves the share x as cloud.
constexpr uint32_t kSkyNoise = 64;
std::vector<uint8_t> skyNoise();

// The colours of a Quake sky texture: the left half is the front layer (index 0 see-through), the right half what is behind.
struct SkyTones {
    std::array<uint32_t, 4> tone{};  // RGBA8, r in the lowest byte: the clouds, their bright parts, the sky behind, its bright parts
    float cover = 0;                 // how much of the front layer is cloud; also the alpha of tone[0]
    bool clouds = false;             // false: stars or nothing at all, better left as Quake draws it
};
SkyTones skyTones(const WorldTexture& t, const std::array<uint8_t, 768>& palette);

// The tones in the hue of rgb, each as light as before (world.frag dye()); all zero changes nothing.
std::array<uint32_t, 4> dyed(std::array<uint32_t, 4> tone, const std::array<float, 3>& rgb);

bool isSky(const std::string& textureName);  // "sky*"
// Quake's own sky: alpha 0 where the front layer is see-through and 255 elsewhere. Those texels take the clouds' mean
// colour, so filtered edges fade out instead of going black.
void skyAlpha(const WorldTexture& t, std::vector<uint8_t>& rgba);
// "{NAME", a grate or leaves: colour 255 of the map's own texture is a hole. Sets the alpha of `p`, the picture drawn for it
// (0 = hole), and gives the holes the mean colour of the rest, so that no pink comes in at the edges.
bool hasHoles(const std::string& textureName);
void cutHoles(const WorldTexture& t, Picture& p);

}  // namespace qw

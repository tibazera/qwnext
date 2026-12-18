// World loader for M2: turns a BSP29/BSP2/2PSB file into a GPU-agnostic triangle mesh.
// Only the world model (model 0) is built; brush entities come later.
#pragma once
#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

namespace qw {

struct WorldVertex {
    float pos[3];
    float st[2];  // texture space, in texels (divide by the texture size in the shader)
    float lm[2];  // lightmap space, in luxels from the face's lightmap origin (+0.5 = luxel centre)
};

struct WorldFace {
    uint32_t firstIndex = 0, indexCount = 0;
    int32_t texture = -1;      // index into BspWorld::textures, -1 if missing
    uint16_t lmW = 0, lmH = 0; // lightmap size in luxels; 0 = no lightmap (fullbright or sky/water)
    int32_t lightofs = -1;     // byte offset into BspWorld::lighting, -1 = none
    std::array<uint8_t, 4> styles{255, 255, 255, 255};
    uint32_t texFlags = 0;     // texinfo flags (1 = special: sky/water, no lightmap)
};

struct WorldTexture {
    std::string name;
    uint32_t width = 0, height = 0;
    std::vector<uint8_t> pixels;  // mip level 0, palette indices; empty if the BSP holds no pixels (external WAD)
};

struct BspWorld {
    std::vector<WorldVertex> vertices;
    std::vector<uint32_t> indices;
    std::vector<WorldFace> faces;
    std::vector<WorldTexture> textures;
    std::vector<uint8_t> lighting;  // 8-bit greyscale luxels, as stored in the BSP
};

// Returns nothing if the file is malformed. Bounds are checked on every read.
std::optional<BspWorld> loadBspWorld(const std::vector<uint8_t>& bsp);

}  // namespace qw

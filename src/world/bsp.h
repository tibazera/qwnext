// World loader for M2: turns a BSP29/BSP2/2PSB file into a GPU-agnostic triangle mesh.
// Builds every model: model 0 is the world, models 1.. are the brush submodels ("*1", "*2", ...: doors, plats).
#pragma once
#include <array>
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "world/picture.h"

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
    int32_t lightofs = -1;     // byte offset into BspWorld::lighting, -1 = none (with a lightmap of 1x1: black)
    std::array<uint8_t, 4> styles{255, 255, 255, 255};
    bool wet = false;          // its open side is under water or slime (caustics)
    uint32_t texFlags = 0;     // texinfo flags (1 = special: sky/water, no lightmap)
};

struct WorldTexture {
    std::string name;
    uint32_t width = 0, height = 0;
    std::vector<uint8_t> pixels;  // mip level 0, palette indices; empty if the BSP holds no pixels (external WAD)
    int look = 0;                 // of a box of the museum: whose picture (artFolders), 0 = as the settings say
    uint32_t item = 0;            // the brush model (pickup BSP) it was joined with, 0 = the map's own
    Picture picture;              // drawn in its place when not empty; width and height above still scale the coordinates
};

// GLQuake R_TextureAnimation. Textures +0NAME..+9NAME take turns, five a second; +aNAME..+jNAME are the other set, shown by
// an entity whose frame is not 0 (a pressed button). One entry per texture, both lists empty when it does not take part.
struct TextureAnim { std::vector<int32_t> own, other; };
std::vector<TextureAnim> textureAnims(const std::vector<WorldTexture>& textures);
int32_t animatedTexture(const TextureAnim& a, int32_t self, bool pressed, double time);

// What can be seen from where, as the map's own list says. Of a BSP2 file (the museum); of any other, or without the list, everything.
class Sight {
public:
    Sight() = default;
    explicit Sight(const std::vector<uint8_t>& bsp);
    void look(const float eye[3]);                                   // from here
    bool sees(const float middle[3], const float half[3]) const;     // some part of the box may show

private:
    struct Node { float normal[3], dist; int32_t kids[2]; };         // below 0: leaf -1 - n
    int32_t leafAt(const float p[3]) const;
    std::vector<Node> nodes_;
    std::vector<int32_t> lists_;                                     // by leaf, where its list starts in vis_; -1 none
    std::vector<uint8_t> vis_, seen_;                                // seen_: by leaf; empty = all
    int32_t from_ = -1;
};

using SkyTriangle = std::array<float, 9>;
struct BspWorld;
struct Lamp { float pos[3], normal[3], size; uint32_t rgb; };  // a light drawn in a wall's texture: 0xRRGGBB, half width of its halo
std::vector<Lamp> lamps(const BspWorld& w, const uint8_t* palette);  // of the map itself (gl_coronas); palette: 768 bytes
std::vector<SkyTriangle> skyTriangles(const BspWorld& w);  // of the map itself (rain)

struct BspWorld {
    std::vector<WorldVertex> vertices;
    std::vector<uint32_t> indices;
    std::vector<WorldFace> faces;
    std::vector<WorldTexture> textures;
    std::vector<uint8_t> lighting;  // 8-bit greyscale luxels, as stored in the BSP
    std::vector<uint8_t> colors;    // the same luxels as RGB, three bytes for each of `lighting`; empty = the map has only grey light
    // faces[firstFace .. firstFace+numFaces) of each model; models[0] is the world.
    struct Model { uint32_t firstFace = 0, numFaces = 0; };
    std::vector<Model> models;
    std::vector<std::vector<std::array<float, 6>>> creases;  // worldCreases of each model, when worked out ahead of the upload
    // First info_player_start (else info_player_deathmatch) from the entity lump: the camera when nobody plays.
    struct Spawn { float origin[3] = {0, 0, 0}; float yaw = 0; };
    std::optional<Spawn> spawn;
    std::string sky;  // "sky" or "skyname" of worldspawn: the pictures the map was made for
};

// The edges where two faces of a model meet at an angle, as "from, to" pairs: the lines of gl_outline 2. Faces share
// only parts of their edges, so it is worked out along whole lines. Liquids and sky have none.
std::vector<std::array<float, 6>> worldCreases(const BspWorld& w, const BspWorld::Model& m);

// Appends model 0 of `item` (a pickup BSP such as maps/b_shell0.bsp) to `world` as one more brush model, with its
// textures and lighting rebased. Returns the new model index. Call before building the lightmap atlas.
uint32_t appendBspModel(BspWorld& world, const BspWorld& item);

std::string mapSky(const std::string& entities);  // see BspWorld::sky
// Parses the spawn point out of an entity lump text; nothing if there is none.
std::optional<BspWorld::Spawn> findSpawn(const std::string& entities);

// Returns nothing if the file is malformed. Bounds are checked on every read.
std::optional<BspWorld> loadBspWorld(const std::vector<uint8_t>& bsp);

// Coloured light from a MAP.lit file (QLIT version 1) into world.colors. False, and nothing changed, when it is not one
// or was made for another map. Colours inside the BSP itself (BSPX RGBLIGHTING) are read by loadBspWorld.
bool readLit(BspWorld& world, const std::vector<uint8_t>& lit);

}  // namespace qw

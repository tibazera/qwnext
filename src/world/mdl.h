// Quake MDL (alias model) loader for M2: unrolled triangles per pose, every skin, no interpolation data.
#pragma once
#include <cstdint>
#include <optional>
#include <string>
#include <string>
#include <vector>

namespace qw {

struct MdlVertex {
    float pos[3];  // model space (scale * packed + translate)
    float st[2];   // texels; onseam back-face corners already shifted by half the skin width
    float normal[2] = {0, 0};  // octahedral, outwards and smooth across the skin's seams; weld works it out
};

struct MdlModel {
    // Quake model flags: EF_ROCKET 1, EF_GRENADE 2, EF_GIB 4, EF_ROTATE 8, EF_TRACER 16, EF_ZOMGIB 32, EF_TRACER2 64, EF_TRACER3 128
    uint32_t flags = 0;
    uint32_t skinWidth = 0, skinHeight = 0;
    std::vector<uint8_t> skin;  // first skin (first of a group), palette indices
    std::vector<std::vector<uint8_t>> moreSkins;  // skins 1 and up (first of a group each), same size
    uint32_t vertsPerPose = 0;  // 3 * triangles, until weld
    std::vector<uint32_t> indices;     // of the triangles' corners in a pose; empty: every three vertices are a triangle
    // Poses in file order: a simple frame is one pose, a group frame contributes all its poses.
    std::vector<MdlVertex> poses;      // poseCount * vertsPerPose
    std::vector<uint32_t> frameFirstPose, frameNumPoses;  // per frame index as the server sends it
    std::vector<std::vector<float>> frameTimes;          // group frames: cumulative interval ends
};

// Returns nothing on a malformed file; all reads bounds-checked.
std::optional<MdlModel> loadMdl(const std::vector<uint8_t>& data);

// A Quake 3 model (MD3, version 15) as the same thing: one pose per frame, st from 0 to 1 (a 1x1 skin), the skin's file
// name as the model gives it in `skinFile`. ponytail: surfaces are joined, so they share the first one's picture.
std::optional<MdlModel> loadMd3(const std::vector<uint8_t>& data, std::string& skinFile);

// Player skin from an 8-bit PCX (skins/NAME.pcx, QW Skin_Cache): decoded into w x h palette indices, cropped or
// padded with 0. Nothing on a malformed or non-8-bit file, or one 320x200 or larger (QW's limit).
std::optional<std::vector<uint8_t>> loadPcxSkin(const std::vector<uint8_t>& data, uint32_t w, uint32_t h);

// Not a Quake flag: marks a sprite frame built by loadSprFrames (drawn facing the camera, index 255 see-through).
constexpr uint32_t kMdlSpriteFlag = 1u << 31;

// A Quake sprite (IDSP version 1) as one single-pose quad model per frame, in the sprite's own frame order; a group
// frame contributes its first picture. Quad in model space: y = left, z = up, so the camera's angles face it.
std::optional<std::vector<MdlModel>> loadSprFrames(const std::vector<uint8_t>& data);

// Gives each texel no triangle uses the colour of the nearest one in use. The rest of a skin is a background (blue around
// flames, black around players) that filtering and mipmaps pull into the model's edges from afar. loadMdl does its own skins.
void padSkin(const MdlModel& m, std::vector<uint8_t>& skin);

// The unit vector as two numbers, and back (world.vert has the same).
void packNormal(const float n[3], float out[2]);
void unpackNormal(const float in[2], float n[3]);

// Joins the corners that are the same vertex in every pose (a quarter to a sixth is left) and fills `indices`. The last step:
// the other functions here want whole triangles, except padSkin.
void weld(MdlModel& m);

// Leaves out every triangle with a fullbright corner: a torch without its fire. May leave none (vertsPerPose 0).
void dropFullbright(MdlModel& m);
// The same with the flash of a weapon in hand, a part that waits behind it and jumps to the muzzle when it shoots. Call before weld.
void dropFlash(MdlModel& m);

// Pose for a frame at time t (group frames animate by their intervals). Out-of-range frames use frame 0.
uint32_t mdlPose(const MdlModel& m, int frame, double t);

}  // namespace qw

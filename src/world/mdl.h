// Quake MDL (alias model) loader for M2: unrolled triangles per pose, first skin, no interpolation data.
#pragma once
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

namespace qw {

struct MdlVertex {
    float pos[3];  // model space (scale * packed + translate)
    float st[2];   // texels; onseam back-face corners already shifted by half the skin width
};

struct MdlModel {
    uint32_t skinWidth = 0, skinHeight = 0;
    std::vector<uint8_t> skin;  // first skin (first of a group), palette indices
    uint32_t vertsPerPose = 0;  // 3 * triangles
    // Poses in file order: a simple frame is one pose, a group frame contributes all its poses.
    std::vector<MdlVertex> poses;      // poseCount * vertsPerPose
    std::vector<uint32_t> frameFirstPose, frameNumPoses;  // per frame index as the server sends it
    std::vector<std::vector<float>> frameTimes;          // group frames: cumulative interval ends
};

// Returns nothing on a malformed file; all reads bounds-checked.
std::optional<MdlModel> loadMdl(const std::vector<uint8_t>& data);

// Pose for a frame at time t (group frames animate by their intervals). Out-of-range frames use frame 0.
uint32_t mdlPose(const MdlModel& m, int frame, double t);

}  // namespace qw

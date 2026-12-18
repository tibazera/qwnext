// What the renderer needs from the protocol state: map, camera eye and the visible entities.
// Shared by demo playback and the live spectator.
#pragma once
#include <string>
#include <vector>
#include "proto/svc.h"

namespace qw {

struct SceneEntity {
    std::string model;  // precache name: "progs/x.mdl" or "*N" for a BSP submodel
    int frame = 0;
    float origin[3] = {0, 0, 0}, angles[3] = {0, 0, 0};
};

struct Scene {
    std::string map;        // models[1], empty before the modellist
    int tracked = -1;       // player slot the eye follows, -1 = none
    float eye[3] = {0, 0, 0}, angles[3] = {0, 0, 0};
    std::vector<SceneEntity> entities;
};

// Players in the newest playerinfo batch, minus spectators.
bool playerCurrent(const SvcParser& p, int slot);

// Fills the scene from the parser. track >= 0 follows that slot if current; otherwise (or if it is gone) the first
// current player. Without any current player, tracked stays -1 and the caller keeps its free camera.
void buildScene(const SvcParser& p, int track, Scene& out);

}  // namespace qw

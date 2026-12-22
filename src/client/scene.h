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
    int colors = -1;  // progs/player.mdl bodies: top << 4 | bottom (0..13 each), skin rows translated; -1 = skin as is
    int slot = -1;    // the player slot whose colours these are (one translated skin per slot)
    std::string skin;  // userinfo "skin" (skins/NAME.pcx), empty or unsafe = the model's own skin
};

// The userinfo "skin" if it is a safe file name (letters, digits, - _ ., no "..", up to 32 bytes); else empty.
std::string playerSkinName(const std::string& userinfo);

// QW userinfo colours of a player: topcolor << 4 | bottomcolor, each clamped to 0..13 like the original client.
int playerColors(const std::string& userinfo);
// The 16-entry shirt (16..31) and pants (96..111) palette rows of a skin, moved to the player's colours (R_TranslatePlayerSkin).
void translateSkin(std::vector<uint8_t>& skin, int colors);

struct Scene {
    std::string map;        // models[1], empty before the modellist
    int tracked = -1;       // player slot the eye follows, -1 = none
    float eye[3] = {0, 0, 0}, angles[3] = {0, 0, 0};
    std::vector<SceneEntity> entities;
};

// ezQuake teamcolor/enemycolor: bodies on refSlot's team (same non-empty "team" key, or refSlot itself) get
// teamColors, the rest enemyColors; -1 leaves the player's own colours.
void forceColors(const SvcParser& p, int refSlot, int teamColors, int enemyColors, Scene& s);

// Players in the newest playerinfo batch, minus spectators.
bool playerCurrent(const SvcParser& p, int slot);

// Fills the scene from the parser. track >= 0 follows that slot if current; otherwise (or if it is gone) the first
// current player. Without any current player, tracked stays -1 and the caller keeps its free camera.
void buildScene(const SvcParser& p, int track, Scene& out);

}  // namespace qw

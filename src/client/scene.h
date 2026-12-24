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
    int number = 0;   // packet entity number (trails follow it), 0 = not a packet entity
    int slot = -1;    // the player slot whose colours these are (one translated skin per slot)
    std::string skin;  // userinfo "skin" (skins/NAME.pcx), empty or unsafe = the model's own skin
    bool inHand = false;  // the weapon of the view: drawn in front of the walls it reaches into
};

// The userinfo "skin" if it is a safe file name (letters, digits, - _ ., no "..", up to 32 bytes); else empty.
std::string playerSkinName(const std::string& userinfo);
std::string infoStr(const std::string& info, const std::string& key);  // a \\key\\value userinfo field, "" if absent
std::string safeSkinName(std::string name);  // the same rules for any name: the name, or empty

// QW userinfo colours of a player: topcolor << 4 | bottomcolor, each clamped to 0..13 like the original client.
int playerColors(const std::string& userinfo);
// The 16-entry shirt (16..31) and pants (96..111) palette rows of a skin, moved to the player's colours (R_TranslatePlayerSkin).
void translateSkin(std::vector<uint8_t>& skin, int colors);

// A dynamic light (Quake dlight): lights the world and alias models within radius units.
struct SceneLight {
    float origin[3] = {0, 0, 0};
    float radius = 0;
    float color[3] = {1, 1, 1};  // used with r_colorlights; about 1 on average, so the brightness stays Quake's
    bool extra = false;          // a light Quake does not have (lightning hits): only with r_colorlights
};

struct Scene {
    std::string map;        // models[1], empty before the modellist
    int tracked = -1;       // player slot the eye follows, -1 = none
    float eye[3] = {0, 0, 0}, angles[3] = {0, 0, 0};
    std::vector<SceneEntity> entities;
    std::vector<SceneLight> lights;  // effects glows, muzzle flashes, explosions; Assets users add rocket lights
};

// ezQuake teamcolor/enemycolor, teamskin/enemyskin and noskins.
struct ForcedLooks {
    int teamColors = -1, enemyColors = -1;  // -1 = the player's own
    std::string teamSkin, enemySkin;        // safe skin names (playerSkinName rules), empty = the player's own
    bool noSkins = false;                   // every body uses the model's skin (before team/enemy skins)
};
// Bodies on refSlot's team (same non-empty "team" key, or refSlot itself) get the team looks, the rest the enemy ones.
void forceLooks(const SvcParser& p, int refSlot, const ForcedLooks& f, Scene& s);

// Players in the newest playerinfo batch, minus spectators.
bool playerCurrent(const SvcParser& p, int slot);

// Fills the scene from the parser. track >= 0 follows that slot if current; otherwise (or if it is gone) the first
// current player. Without any current player, tracked stays -1 and the caller keeps its free camera.
void buildScene(const SvcParser& p, int track, Scene& out, bool trackedBody = false);  // trackedBody: chase camera

}  // namespace qw

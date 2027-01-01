// What the renderer needs from the protocol state: map, camera eye and the visible entities.
// Shared by demo playback and the live spectator.
#pragma once
#include <algorithm>
#include <array>
#include <string>
#include <vector>
#include "client/colors.h"
#include "proto/svc.h"

namespace qw {

class Motion;
class Collision;

// r_shaftalpha as it is drawn. 0 is a solid bolt, as in ezQuake, whose files carry it; and no value hides the bolt.
inline float boltAlpha(float v) { return v > 0 ? std::clamp(v, 0.25f, 1.0f) : 1.0f; }
inline constexpr const char* kOwnBolt = "progs/bolt of ours.mdl";  // no file: lightning made here (r_shaftlook 1)
enum : int { kArtDefault = 0, kArtQuake, kArtRemaster, kArtNew, kArtNquake, kArtCamquake, kArtFaithful, kArtSkin };  // SceneEntity::art: as the settings say, or always this one (the gallery); kArtSkin + n: the n-th skin of the weapon

struct SceneEntity {
    std::string model;  // precache name: "progs/x.mdl" or "*N" for a BSP submodel
    int frame = 0;
    float origin[3] = {0, 0, 0}, angles[3] = {0, 0, 0};
    int colors = -1;  // progs/player.mdl bodies: colorPair of their shirt and trousers; -1 = skin as is
    int number = 0;   // packet entity number (trails follow it), kRdMaxEdicts + n for the n-th static one, 0 = neither
    int effects = 0;  // of a living player: 64 quad, 128 pent (teamquadskin and the like)
    int skinnum = 0;  // which of the model's own skins (green, yellow and red armour are one model)
    int holder = -1;  // the player slot whose hands hold this weapon (vwep), -1 = not such a weapon
    int slot = -1;    // the player slot whose colours these are (one translated skin per slot)
    std::string skin;  // userinfo "skin" (skins/NAME.png, .tga, .jpg or .pcx), empty or unsafe = the model's own skin
    bool inHand = false;  // the weapon of the view: drawn in front of the walls it reaches into
    int art = kArtDefault;
    float length = 1;     // of the weapon of the view, along the barrel (r_viewmodelsize)
    float glow = 1;       // r_shaftglow
    float alpha = 1;      // r_shaftalpha
    int tint = -1, tintMode = 0;  // r_teamskincolor, r_enemyskincolor: 0xRRGGBB over the skin and r_skincolormode; -1 = none
    bool shines = false;  // full bright whatever the light around (gl_custom_*_fullbright)
    int shell = -1;  // gl_powerupshells
    std::string plate = {};  // the words of a plate of the museum, in place of a model; hang says how large it is
    int outline = -1;     // gl_outline: 0xRRGGBB of the line around it, -1 = none
    int xray = -1;        // gl_spec_xray: 0xRRGGBB of what a wall hides of it, -1 = nothing
    float hang[2] = {0, 0};  // on a rack of the museum: still, its middle at the origin, as large as fits in this width and height
    bool sideways = false;   // and with its longer side to the front
    float turned = 0;        // degrees around its middle; then it fits whichever way it faces
    bool turns = false;
};

// The two bodies a player may have: Quake's, with its weapon, and the one of vwep, that holds another model.
inline bool isBody(const std::string& model) { return model == "progs/player.mdl" || model == "progs/vwplayer.mdl"; }

// A fire of the map (a static progs/flame.mdl or flame2.mdl): 1 torch on a wall, 2 flame, 3 large flame; 0 = none.
int flameKind(const SceneEntity& e);

// The userinfo "skin" if it is a safe file name (letters, digits, - _ ., no "..", up to 32 bytes); else empty.
std::string playerSkinName(const std::string& userinfo);
std::string infoStr(const std::string& info, const std::string& key);  // a \\key\\value userinfo field, "" if absent; a name comes without its colour codes
std::string safeSkinName(std::string name);  // the same rules for any name: the name, or empty

// QW userinfo colours of a player: colorPair. Above the ones we know: 13, like the original client.
int playerColors(const std::string& userinfo);
// The 16-entry shirt (16..31) and pants (96..111) palette rows of a skin, moved to the player's colours (R_TranslatePlayerSkin).
std::array<uint8_t, 768> playerPalette(std::array<uint8_t, 768> palette, int colors);

// A dynamic light (Quake dlight): lights the world and alias models within radius units.
struct SceneLight {
    float origin[3] = {0, 0, 0};
    float radius = 0;
    float color[3] = {1, 1, 1};  // used with r_colorlights; about 1 on average, so the brightness stays Quake's
    bool extra = false;          // a light Quake does not have (lightning hits): only with r_colorlights
};

struct Scene {
    double now = 0;         // the moment it shows, on SvcParser::now's clock
    std::string map;        // models[1], empty before the modellist
    int tracked = -1;       // player slot the eye follows, -1 = none
    float eye[3] = {0, 0, 0}, angles[3] = {0, 0, 0};
    std::vector<SceneEntity> entities;
    std::vector<SceneLight> lights;  // effects glows, muzzle flashes, explosions; Assets users add rocket lights
    std::vector<std::array<float, 3>> beamEnds;  // where each of SvcParser::beams is drawn to
};

// ezQuake teamcolor/enemycolor, teamskin/enemyskin and noskins.
struct ForcedLooks {
    int teamColors = -1, enemyColors = -1;  // -1 = the player's own
    std::string teamSkin, enemySkin;        // safe skin names (playerSkinName rules), empty = the player's own
    bool noSkins = false;                   // every body uses the model's skin (before team/enemy skins)
    int teamByPlayer = 0, enemyByPlayer = 0;  // teamforceskins, enemyforceskins: a skin per player, called 1 name, 2 userid, 3 t1 t2 / e1 e2
    std::array<std::string, 3> teamPower = {}, enemyPower = {};  // team/enemy quadskin, pentskin and bothskin, empty = as without them
    int teamTint = -1, enemyTint = -1;       // r_teamskincolor, r_enemyskincolor: 0xRRGGBB, -1 = none
    int tintMode = 0, tintModeDead = -1;     // r_skincolormode; r_skincolormodedead, -1 = the same
};
// What the server lets a player force (serverinfo fpd: 256 no skins, 512 no colours). Demos and spectators are free.
ForcedLooks allowedLooks(ForcedLooks f, int fpd);
// Bodies on refSlot's team (same non-empty "team" key, or refSlot itself) get the team looks, the rest the enemy ones.
void forceLooks(const SvcParser& p, int refSlot, const ForcedLooks& f, Scene& s);

// gl_outline 1: a line around every model but eyes, fire and lightning. team and enemy: of the players, -1 = as the rest.
// r_shadows: x y z radius of what throws a round shadow on the floor: 1 players, 2 items too. The nearest 32 to eye.
std::vector<std::array<float, 4>> shadowsOf(const Scene& s, int which, const float eye[3]);
// gl_powerupshells: a bright line around players with quad (blue), pentagram (red) or both, and around the weapon they hold.
void powerupShells(Scene& s);
// gl_spec_xray, for viewers only: the living players within reach of eye (0 = all) show through walls, in the color of their shirt.
void xrayPlayers(Scene& s, const float eye[3], float reach);
void outlineModels(const SvcParser& p, int refSlot, int color, int team, int enemy, bool shirts, Scene& s);  // shirts: players in the color of theirs

// Players in the newest playerinfo batch, minus spectators.
bool playerCurrent(const SvcParser& p, int slot);
bool playerPresent(const SvcParser& p, int slot);  // in the game and not a spectator, in sight or not
int newestPlayerSequence(const SvcParser& p);  // of the packet that last had players, 0 = none yet

struct SceneOptions {
    bool trackedBody = false;         // chase camera: the followed player's body too
    const Motion* motion = nullptr;   // where things are between packets; none = just what the newest packet says
    // With motion and world, a player's lightning leaves the shooter as drawn, follows the aim on every frame and stops
    // at the map (cl_fakeshaft, for everyone: the server only says where it goes 10 times a second).
    const Collision* world = nullptr;
    float fakeShaft = 1;  // 0 = where the server said, 1 = where the shooter looks
    int muzzleFlash = 1;      // cl_muzzleflash: 0 none, 2 not the followed player's
    int powerupGlow = 1;      // r_powerupglow: the same
    float explosionLight = 1;  // r_explosionlight: 0 none, else 150 + 200 of it as the radius
    // SvcParser::vwep with "" where a model's file is missing (that player shows the usual body); none: no such weapons.
    const std::vector<std::string>* vwep = nullptr;
    bool explosionSprite = true;  // r_explosiontype: some kinds have none
    bool greenExplosions = false;  // r_explosiontype 8
    float muzzleScale = 1, glowScale = 1;  // cl_muzzleflash_scale, r_powerupglow_scale: how bright those lights are
};

// ezQuake's filters of what is not worth seeing: cl_deadbodyfilter (1 bodies that lie still, 2 and 3 all of them),
// cl_gibfilter, cl_backpackfilter and r_drawflame 0.
struct SceneFilter {
    int deadBodies = 0;
    bool gibs = false, backpacks = false, flames = false;
    bool nails = false, rockets = false;  // cl_hidenails, cl_hiderockets
};
void filterScene(const SceneFilter& f, Scene& s);
// The items (and the bodies that only mark a place, as KTX's spawn points) the camera stands in are left out: from inside
// a model only its back faces are seen.
void leaveOutAround(const float camera[3], Scene& s);

// gl_custom_lg|rocket|grenade|spike_color and _fullbright: what flies in one plain colour, 0xRRGGBB, -1 = as it is.
struct ProjectileColor {
    int color = -1;
    bool shines = true;
};
struct ProjectileColors {
    ProjectileColor lightning, rocket, grenade, spike;
};
void colorProjectiles(const ProjectileColors& c, Scene& s);
void rocketsAsGrenades(Scene& s);  // cl_r2g: only what is drawn

// Fills the scene from the parser. track >= 0 follows that slot if current; otherwise (or if it is gone) the first
// current player. Without any current player, tracked stays -1 and the caller keeps its free camera.
constexpr int kNobody = -2;  // as the track: follow nobody (a free camera); -1 is whoever is in sight
bool racing(const SvcParser& p);  // KTX's race: everyone on the same way at once
bool otherRacer(const SvcParser& p, int track, int entity);  // a sound of a runner who is not the one we play or watch
void buildScene(const SvcParser& p, int track, Scene& out, const SceneOptions& o = {});
void hideTrackedEyes(Scene& scene);

}  // namespace qw

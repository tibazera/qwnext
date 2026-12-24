// Weapon skins and the rules of play. A skin is a folder arsenal/WEAPON/ID in a game dir or a .pk3, with a skin.txt and
// files named as the game's: v_rock2.md3 (or .mdl), v_rock2_0.png, v_rock2_0_luma.png... What it lacks comes from our own set.
#pragma once
#include <map>
#include <string>
#include <vector>

#include "fs/vfs.h"
#include "world/mdl.h"

namespace qw {

// The weapons a skin can dress, in the order of their keys, and the models of each.
struct WeaponSet { const char *id, *name; std::vector<const char*> models; };
const std::vector<WeaponSet>& weapons();
std::string weaponOf(const std::string& model);  // "progs/missile.mdl" -> "rl"; "" = no weapon's

struct WeaponSkin {
    std::string weapon, id, name, author;
    int frags = 0;  // how many frags with the weapon open it; 0 = open
};
bool skinId(const std::string& s);  // a-z 0-9 _ -, at most 24
WeaponSkin parseSkin(const std::string& weapon, const std::string& id, const std::string& text);
std::vector<WeaponSkin> findSkins(const Vfs& vfs);  // by weapon, then the easiest first

// Makes a model stand where the game's own stands: about its size and place, a frame for each of its frames (a still one
// moves as the original does). False if it has some other number of frames.
bool fitModel(const MdlModel& original, MdlModel& m);

// Which weapon `me` killed with, from the server's obituary (KTX and the original game); "" = not a kill of ours.
std::string killWeapon(const std::string& line, const std::string& me);

// The frags of this computer, "rl 12" a line. ponytail: a plain file anybody can edit; a skin that must be earned
// for real needs a server that keeps the count.
std::map<std::string, int> loadFrags(const std::string& path);
bool saveFrags(const std::string& path, const std::map<std::string, int>& frags);

// What ezQuake's rulesets forbid and this client has. They bind while playing; watching and demos are free.
struct Ruleset {
    bool classicParticles = false;  // Quake's squares, neither our effects nor none at all
    bool ownPack = false;           // the backpack stays as the game's
    bool ownPlayer = false;         // the player's model too
    bool noDrawFlat = false;
};
const std::vector<std::string>& rulesetNames();
Ruleset rulesetOf(const std::string& name);

}  // namespace qw

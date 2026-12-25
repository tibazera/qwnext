// What the player knows, in words: where he is (.loc files), what he took, what he looks at, what he needs. Feeds the
// $macros and %letters of messages and ezQuake's ready-made team messages (tp_msg...). Rules after ezQuake's teamplay.c
// and tp_msgs.c.
#pragma once
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

#include "client/scene.h"
#include "client/script.h"

namespace qw {

struct LocPoint { float at[3]; std::string name; };
std::vector<LocPoint> readLocs(const std::string& text);  // lines "X Y Z NAME", in eighths of a unit

// tp_pickup, tp_took and tp_point: which things count, "default" or names and groups of them ("powerups ra -suit"); with
// tp_tookpriorities and tp_pointpriorities 1 the first of the list matters most.
struct ItemList {
    uint32_t flags = 0;
    std::array<int, 26> rank{};  // by bit, 1 the first; 0 = not in the list
    int rankOf(uint32_t flag) const;  // the best of its bits, 0 = none
};
ItemList itemList(const std::string& text, bool pointing);
// What the list says after the command with these words: one that starts with + or - changes it, any other replaces it.
std::string editItemList(const std::string& now, const std::vector<std::string>& words);
std::string itemNames(const std::string& text, bool pointing);  // for the console

class Teamplay {
public:
    std::vector<LocPoint> locs;
    // cvar: the names of things (tp_name_...) and what counts as needing (tp_need_...).
    explicit Teamplay(Lookup cvar) : cvar_(std::move(cvar)) {}

    std::string location(const float at[3]) const;  // of the nearest point
    std::string locationColor(const std::string& word) const;       // "f00" for ra: that of tp_name_ra; "" = the word says no item
    std::string coloredLocation(const std::string& place) const;    // tp_loc_color: each item in its colour, a place without any in one of its own

    // Once per frame, before `scene` is rebuilt: the player's state, what was on screen, and the sounds that he made since
    // the last call. Returns the aliases to run: f_spawn, f_respawn, f_death, f_took, f_weaponchange.
    std::vector<std::string> frame(const SvcParser& p, const Scene& scene, const float at[3], const float angles[3], const Collision* map,
                                   const std::vector<std::string>& sounds, double now);

    static const std::vector<std::string>& macroNames();  // all that macro knows, for the command macrolist
    std::optional<std::string> macro(const std::string& name);  // lower case, without the '$'
    std::string letters(const std::string& text);               // %h, %l, %a... of a chat line
    bool silent = false;  // set by macro: tp_tooksilent or tp_pointsilent, and there was nothing to tell. The caller clears it before each line.
    // tp_msgreport, tp_msgcoming...: the text to say to the team, still with $names; empty = nothing to say. Nothing = no such command.
    std::optional<std::string> message(const std::string& command);

    bool mateAhead(bool enemiesToo) { look(); return pointFlag_ & (kMate | (enemiesToo ? kFoe : 0u)); }  // cl_autoshownick

private:
    static constexpr uint32_t kMate = 1u << 21, kFoe = 1u << 22;  // kTeammate and kEnemy of teamplay.cpp
    Lookup cvar_;
    std::array<int, 32> stats_{};
    std::array<int, 32> last_{};
    float at_[3] = {0, 0, 0};
    float angles_[3] = {0, 0, 0};
    double now_ = 0;
    std::string player_, map_, teams_[2];
    bool teamGame_ = false, alive_ = false, started_ = false;
    int deathmatch_ = 0;
    // took, saw and lost
    uint32_t tookFlag_ = 0, powers_ = 0;
    double tookAt_ = -1e9, diedAt_ = -1e9, droppedAt_ = -1e9, powersAt_ = -1e9;
    std::string took_, tookLoc_, deathLoc_, dropLoc_, reported_;
    // what may be pointed at, as of the last frame
    struct Seen { uint32_t flag; std::string name; float at[3], center[3]; float radius; };
    std::vector<Seen> seen_;
    const Collision* world_ = nullptr;
    uint32_t pointFlag_ = 0;
    double pointAt_ = -1;
    std::string point_, pointLoc_;

    std::string name(const char* what) const { return cvar_(std::string("tp_name_") + what).value_or(what); }
    int number(const char* cvar) const { return std::atoi(cvar_(cvar).value_or("0").c_str()); }
    std::string list(const std::vector<std::string>& parts) const;  // joined by tp_name_separator, tp_name_none if empty
    void look();
    std::string need(uint32_t& flags, bool rl = true) const;
    std::string powerups(bool colours) const;
    std::string weapon(int number) const;
    void taken(uint32_t flag, const std::string& name, std::vector<std::string>& events);
};

}  // namespace qw

// Player movement prediction: the BSP clipping hulls and a port of the server's pmove.c (id Software and ZQuake, GPLv2+).
// The client replays its unacknowledged commands from the last server state, so its own movement shows at once.
#pragma once
#include <array>
#include <cstdint>
#include <optional>
#include <vector>

namespace qw {

enum Contents { kContentsEmpty = -1, kContentsSolid = -2, kContentsWater = -3, kContentsSlime = -4, kContentsLava = -5 };

// The world's clipping hulls: hull 0 (points, built from the nodes and leafs) and hull 1 (the player box) of each model.
class Collision {
public:
    static std::optional<Collision> load(const std::vector<uint8_t>& bsp);  // BSP29, BSP2 and 2PSB; nothing if malformed

    struct Trace {
        bool allsolid = false, startsolid = false;
        float fraction = 1;
        float endpos[3] = {0, 0, 0};
        float normal[3] = {0, 0, 0};
        int ent = -1;  // physent index that stopped the move
    };
    // One brush model in the world at an offset (model 0 = the world at 0 0 0; doors and lifts move theirs).
    struct Physent { int model = 0; float origin[3] = {0, 0, 0}; };

    int pointContents(const float p[3]) const;  // hull 0 of the world
    int pointContents(const std::vector<Physent>& ents, const float p[3]) const;  // of every brush model
    bool hull1Solid(int model, const float p[3]) const;
    static constexpr int kPlayerBox = -2;       // Physent::model of another player (PM_HullForBox)
    Trace trace(const std::vector<Physent>& ents, const float start[3], const float end[3]) const;  // hull 1
    Trace traceLine(const std::vector<Physent>& ents, const float start[3], const float end[3]) const;  // hull 0: a point
    size_t models() const { return heads_.size(); }
    std::array<uint8_t, 4> ambient(const float p[3]) const;  // how loud water, wind, slime and lava are here (s_ambientlevel), as the map says
    bool bounds(int model, float mins[3], float maxs[3]) const;  // as the map has them; false without such a model

private:
    struct Plane { float n[3]; float d; int type; };
    struct Node { int plane; int child[2]; };  // child < 0: contents
    std::vector<Plane> planes_;
    std::vector<Node> hull0_, clip_;
    std::vector<std::array<std::array<uint8_t, 4>, 2>> ambient_;  // of the leaves of each hull0_ node
    std::vector<int> heads_, heads0_;  // hull 1 head clipnode and hull 0 head node of each model
    std::vector<std::array<float, 6>> bounds_;  // of each model: mins, maxs
    int box_ = kContentsEmpty;         // hull 1 head of a player's box
    int contents(const std::vector<Node>& h, int num, const float p[3]) const;
    enum class Hit { Empty, Solid, Blocked };
    struct Walk { Trace t; int leaves = 0; bool open = false; };  // open: some of the line was out of solid
    Hit walk(const std::vector<Node>& h, int num, float p1f, float p2f, const float p1[3], const float p2[3], Walk& w) const;
    Trace sweep(const std::vector<Node>& h, const std::vector<int>& heads, int box, const std::vector<Physent>& ents,
                const float start[3], const float end[3]) const;
};

struct Movevars {  // svc_serverdata movevars, then the serverinfo keys pm_*
    float gravity = 800, stopspeed = 100, maxspeed = 320, spectatormaxspeed = 500, accelerate = 10, airaccelerate = 0.7f,
          wateraccelerate = 10, friction = 4, waterfriction = 4, entgravity = 1;
    float bunnyspeedcap = 0, ktjump = 1;
    bool slidefix = false, airstep = false, pground = false, rampjump = false;
};

enum class PmType { Normal, Dead, Fly, None };  // None: only the server moves it (PM_NONE, PM_LOCK)

struct PmoveState {
    float origin[3] = {0, 0, 0}, velocity[3] = {0, 0, 0};
    PmType type = PmType::Normal;
    bool onground = false;
    int ground = -1;        // the physent stood on, -1 = none
    bool jumpHeld = false;  // from a jump until the button is let go: no pogo stick
    float waterjumptime = 0;
    int waterlevel = 0, watertype = kContentsEmpty;
};

struct PmoveCmd {
    float angles[3] = {0, 0, 0};
    float forward = 0, side = 0, up = 0;
    int buttons = 0;
    float msec = 0;
};

// PM_PlayerMove for one command (CL_PredictUsercmd: split in halves above 50 ms). ents[0] must be the world.
void playerMove(const Collision& c, const std::vector<Collision::Physent>& ents, const Movevars& mv, const PmoveCmd& cmd, PmoveState& s);

// PM_SpectatorMove: a spectator flies through everything.
void spectatorMove(const Movevars& mv, const PmoveCmd& cmd, float origin[3], float velocity[3]);

}  // namespace qw

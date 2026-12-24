// Player movement prediction: the BSP clipping hulls and a port of QuakeWorld's pmove.c (id Software, GPLv2+).
// The client replays its unacknowledged commands from the last server state, so its own movement shows at once.
#pragma once
#include <cstdint>
#include <optional>
#include <vector>

namespace qw {

enum Contents { kContentsEmpty = -1, kContentsSolid = -2, kContentsWater = -3, kContentsSlime = -4, kContentsLava = -5 };

// The world's clipping hulls: hull 0 (points, built from the nodes and leafs) and hull 1 (the player box) of each model.
class Collision {
public:
    static std::optional<Collision> load(const std::vector<uint8_t>& bsp);  // BSP29 only; nothing if malformed

    struct Trace {
        bool allsolid = true, startsolid = false;
        float fraction = 1;
        float endpos[3] = {0, 0, 0};
        float normal[3] = {0, 0, 0};
        int ent = -1;  // physent index that stopped the move
    };
    // One brush model in the world at an offset (model 0 = the world at 0 0 0; doors and lifts move theirs).
    struct Physent { int model = 0; float origin[3] = {0, 0, 0}; };

    int pointContents(const float p[3]) const;  // hull 0 of the world
    bool hull1Solid(int model, const float p[3]) const;
    static constexpr int kPlayerBox = -2;       // Physent::model of another player (PM_HullForBox)
    Trace trace(const std::vector<Physent>& ents, const float start[3], const float end[3]) const;  // hull 1
    Trace traceLine(const std::vector<Physent>& ents, const float start[3], const float end[3]) const;  // hull 0: a point
    size_t models() const { return heads_.size(); }

private:
    struct Plane { float n[3]; float d; int type; };
    struct Node { int plane; int child[2]; };  // child < 0: contents
    std::vector<Plane> planes_;
    std::vector<Node> hull0_, clip_;
    std::vector<int> heads_, heads0_;  // hull 1 head clipnode and hull 0 head node of each model
    int box_ = kContentsEmpty;         // hull 1 head of a player's box
    int contents(const std::vector<Node>& h, int num, const float p[3]) const;
    bool recursive(const std::vector<Node>& h, int head, int num, float p1f, float p2f, const float p1[3], const float p2[3], Trace& t) const;
    Trace sweep(const std::vector<Node>& h, const std::vector<int>& heads, int box, const std::vector<Physent>& ents,
                const float start[3], const float end[3]) const;
};

struct Movevars {  // svc_serverdata movevars
    float gravity = 800, stopspeed = 100, maxspeed = 320, spectatormaxspeed = 500, accelerate = 10, airaccelerate = 0.7f,
          wateraccelerate = 10, friction = 4, waterfriction = 4, entgravity = 1;
};

struct PmoveState {
    float origin[3] = {0, 0, 0}, velocity[3] = {0, 0, 0};
    bool onground = false;
    int ground = -1;        // the physent stood on, -1 = none
    bool jumpHeld = false;  // oldbuttons & BUTTON_JUMP: no pogo stick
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
void playerMove(const Collision& c, const std::vector<Collision::Physent>& ents, const Movevars& mv, bool dead,
                const PmoveCmd& cmd, PmoveState& s);

}  // namespace qw

// What the screen shows between packets. A server or a demo says where things are 20 to 77 times a second; the screen
// changes hundreds or thousands of times. Motion gives every player and entity a place on every frame, and OwnView does
// it for our own player, ahead of the server instead of behind it. See docs/modulos/client.md, "Movimento".
#pragma once
#include <algorithm>
#include <cmath>
#include <vector>
#include "client/live.h"
#include "proto/svc.h"
#include "world/pmove.h"

namespace qw {

inline float angleDiff(float to, float from) { return std::remainder(to - from, 360.0f); }  // the short way round

class Motion {
public:
    struct Pose { float origin[3] = {0, 0, 0}, angles[3] = {0, 0, 0}, velocity[3] = {0, 0, 0}; };
    struct View {
        // Playing: other players are drawn a little ahead of the newest packet, where the server's lag compensation
        // takes them to be when it judges our shots, and projectiles at that packet's time plus the time since.
        // Else (demos, spectating): everything one packet late, so nothing is guessed.
        bool playing = false;
        const Collision* world = nullptr;  // playing: the players ahead run into walls, fall and land on the way
        bool raw = false;                  // cl_nolerp: just what the newest packet says
        bool guess = true;                 // cl_predict_players 0: playing too, the other players are one packet late
        bool half = false;                 // cl_predict_half: only half of the way ahead
        bool scale = false;                // cl_predict_scale: less of it for who is slower than a run
        int lerp = 2;                      // cl_predict_lerp: corrections of players 0 at once, 1 evenly, 2 fast, then slowly
        double lerpTime = 0.04;            // _cl_predict_lerp_time, seconds
        std::vector<Collision::Physent> lifts{};  // what a CSQC module moves itself: the packets do not have it, and players stand on it
    };

    void reset() { *this = Motion{}; }
    // Once per frame, before buildScene. now: the source's clock (the base of SvcParser::now), moving on every frame.
    void frame(const SvcParser& p, double now, const View& v);
    double now() const { return now_; }

    // Where a player or an entity is now; one the newest packet did not bring is where its raw state says.
    Pose player(int slot, const PlayerState& raw) const;
    Pose entity(int number, const float origin[3], const float angles[3]) const;
    void place(int slot, const Pose& at) { ownSlot_ = slot; own_ = at; }  // our own player: where OwnView puts it, this frame

private:
    struct Track {
        int packet = 0, seen = 0, model = 0;  // the packet (packets_) that last had it, 0 = none; samples in a row
        double stamp = 0, t = 0;    // when the sample was taken, on the source's clock and on ours
        double late = 0;            // how long before now it is drawn (seconds, negative = ahead)
        float org[3] = {0, 0, 0}, ang[3] = {0, 0, 0};        // the sample
        float vel[3] = {0, 0, 0}, turn[3] = {0, 0, 0};       // how it changes per second
        bool steady = true;         // it moves as it did one packet ago: worth guessing ahead
        float leg = 0;              // seconds; if not 0, a player ahead passes path[0] one leg after t and path[1] after two
        float path[2][3] = {};
        float errOrg[3] = {0, 0, 0}, errAng[3] = {0, 0, 0};  // shown minus computed when the newest packet came
    };
    void take(const SvcParser& p, const View& v, int newest, int players);
    Pose at(const Track& t, float fade) const;
    Pose shown(size_t i, const float origin[3], const float angles[3]) const;

    std::vector<Track> tracks_;  // players by slot, then entities by number
    int packets_ = 0, sequence_ = 0, servercount_ = 0, ownSlot_ = -1;
    Pose own_;
    bool raw_ = false;
    double now_ = 0, taken_ = 0;     // this frame; the frame that took the newest packet
    double arrival_ = -1;            // SvcParser::now of that packet
    double packet_ = 0;              // the same, without the network's jitter
    double offset_ = 0;              // our clock minus the server's (stat 17)
    double step_ = 0.013;            // seconds between packets
    float fade_ = 0, playerFade_ = 0;  // how much of the corrections is left
};

// The other players, where they are drawn: they stop a player too (CL_SetSolidPlayers).
void addPlayers(Solids& s, const SvcParser& p, const Motion& m);

// Stairs: the eye climbs after the feet, faster the farther behind it is (ezQuake: CL_CalcCrouch, 100 to 160 a second,
// which jumps a unit on every 16-unit step).
struct Stairs {
    float z = 0, crouch = 0;  // how high the eye has climbed; how far below the feet's place that leaves it
    float step(float feet, bool onground, float dt) {
        if (onground && feet > z) {
            z = std::min(z + dt * std::max(100.0f, 20 * (feet - z)), feet);
            z = std::max(z, feet - 20);
            crouch = z - feet;
        } else {
            z = feet;
            crouch = std::min(crouch + dt * 150, 0.0f);
        }
        return crouch;
    }
};

// Our own player (CL_PredictMove): the commands the server has not answered are replayed from its newest state, then the
// command still being typed is played for the time since the last send, so the eye moves on every frame with no delay.
// A correction by the server fades instead of jumping, a lift carries the eye, and stairs are climbed, not jumped.
class OwnView {
public:
    void reset() { const float s = smooth; const bool on = predict; *this = OwnView{}; smooth = s; predict = on; }
    // After Motion::frame of the same frame. Holds still while the server is paused.
    void frame(const SvcParser& p, const Collision& c, const PendingMoves& in, const Motion& m);
    bool predict = true;  // cl_nopred: off, just where the server has us
    float smooth = 1;  // cl_predict_smoothview: how slowly a correction fades; 0: at once
    float origin[3] = {0, 0, 0}, velocity[3] = {0, 0, 0};  // the eye is 22 above origin
    bool onground = false;
    int waterlevel() const { return base_.state.waterlevel; }
    float crouch() const { return stairs_.crouch; }  // what the stairs take off origin's height

private:
    struct Base {
        PmoveState state;  // after every command sent
        Solids solids;
        int sent = -1, answered = -1;
    } base_;
    WaterJumps waterjump_{};
    bool have_ = false;
    double last_ = 0, errAt_ = 0;
    float err_[3] = {0, 0, 0};
    int ground_ = 0;        // the brush entity stood on, 0 = the world, a player or the air
    float groundZ_ = 0;     // its height in the last frame
    Stairs stairs_;
};

}  // namespace qw

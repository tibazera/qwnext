// Our own shots at once on servers with antilag 1 that speak EZCSQC: the server sends how each weapon works, the state of
// ours after every command it ran, and what flies; here the commands it has not answered yet are played on top of that.
// The wire format and the rules of the weapons are KTX's and unezQuake's (GPLv2+). See docs/modulos/csqc.md.
#pragma once
#include <array>
#include <functional>
#include <map>
#include <optional>
#include <string>
#include <vector>

#include "client/csqc_host.h"

namespace qw {

struct WeaponStep {  // one state of a weapon's animation
    enum : int { Sound = 1, Projectile = 2, Beam = 4, Flash = 8, Default = 0x10, Attack = 0x20, Branch = 0x40, More = 0x80,
                 SoundAuto = 0x180, LoopTime = 0x280, Sound2 = 0x480 };
    int frame = 0, flags = 0, sound = 0, sound2 = 0, model = 0;
    float velocity[3] = {0, 0, 0}, offset[3] = {0, 0, 0};  // right, forward, up
    int next = 0, other = 0;
    float length = 0;  // seconds
    bool has(int f) const { return (flags & f) == f; }
};
struct WeaponRules {
    int model = 0, impulse = 0, item = 0;
    float attackTime = 0;  // seconds
    std::vector<WeaponStep> steps;
};
struct WeaponState {
    int impulse = 0, weapon = 0, shells = 0, nails = 0, rockets = 0, cells = 0, frame = 0, think = 0, flags = 0;
    float attackFinished = 0, nextThink = 0, time = 0;  // on the clock of our own commands
};

// The weapon of KTX, played forward command by command.
class WeaponSim {
public:
    std::array<WeaponRules, 16> rules;
    int items = 0;         // STAT_ITEMS
    float guardUntil = 0;  // no attack for a moment after a respawn
    std::function<void(const WeaponStep&, const WeaponState&)> effect;  // a step with something to hear or see begins
    void run(WeaponState& s, const Usercmd& c, float seconds, bool alive) const;
    bool ready(int weapon) const { return weapon > 0 && weapon < 16 && rules[static_cast<size_t>(weapon)].model && !rules[static_cast<size_t>(weapon)].steps.empty(); }

private:
    void begin(WeaponState& s, const Usercmd& c, int step) const;
};

class EzPredictor : public GameSide, public GameStream {
public:
    // p, files and cvar outlive it.
    EzPredictor(SvcParser& p, const Vfs& files, const Collision* world, std::function<std::string(const std::string&)> cvar);
    std::function<void()> onSetup;  // the weapons came: tell the server that we are ready

    // GameSide
    bool ok() const override { return true; }
    void packet(int acknowledged, double now) override;
    void command(int sequence, Usercmd& c, int msec, double now) override;
    const CsqcView& frame(const CsqcFrame& f, const PendingMoves& moves) override;
    bool heard(int entity, int channel, const std::string& name, float volume, float attenuation, const float pos[3]) override;
    std::vector<CsqcSound> takeSounds() override { return std::exchange(sounds_, {}); }

    // GameStream
    bool updateEntity(int number, MsgReader& r) override;
    void removeEntity(int number) override;
    bool event(MsgReader&) override { return false; }
    bool tempEntity(MsgReader&) override { return false; }
    void setup(MsgReader& r) override;
    bool ownBeam(const Beam& b) override;
    bool exploded(const float pos[3]) override;

    size_t flights() const { return flights_.size(); }
    const WeaponSim& weapons() const { return sim_; }

private:
    using Vec = std::array<float, 3>;
    struct Flight {
        int number = 0;  // the server's entity; 0 = only ours so far
        int key = 0, model = 0, owner = 0;
        bool grenade = false, rocket = false, resting = false, ended = false, drawn = false, burst = false, matched = false;
        Vec org{}, vel{}, angles{};
        double time = 0;            // of the server's clock: when it was at org
        double born = 0, until = 0; // ours only: on our clock
        Vec error{};                // of what is shown, fading away
        Vec shown{};
        int ground = 0;
        Vec groundOrigin{};
    };
    struct Command { int sequence = 0; Usercmd cmd; float seconds = 0; double sent = 0; };
    struct Saved { int sequence = 0; unsigned revision = 0; WeaponState s; };

    double server() const { return clock_ + ahead_; }
    int number(const char* name) const;
    bool antilag(const char* name) const;  // 0 never, 1 where the server has antilag 1, 2 always
    bool predicts() const;
    void readRules(MsgReader& r);
    void readWeapon(int entity, MsgReader& r);
    void readFlight(int entity, MsgReader& r);
    void kind(Flight& f);
    Vec at(const Flight& f, double time) const;
    void bounce(Flight& f, float dt) const;
    void ride(Flight& f) const;
    bool blocked(const Vec& a, const Vec& b, Vec* hit = nullptr) const;
    bool adopt(Flight& theirs);
    void replay(const PendingMoves& moves);
    void play(const WeaponStep& step, const WeaponState& s, const Command& c, const PendingMoves& moves);
    void sound(int index, int channel);
    void fly(float dt);
    void burst(Flight& f, const Vec& hit);
    void debug(const char* format, ...) const;  // cl_predict_debug: to the terminal

    SvcParser& p_;
    const Vfs& files_;
    const Collision* world_;
    std::function<std::string(const std::string&)> cvar_;
    std::map<std::string, int> flags_;  // MdlModel::flags by model
    WeaponSim sim_;
    std::array<Command, kUpdateBackup> commands_{};
    std::array<Saved, kUpdateBackup> saved_{};
    WeaponState base_;           // after the command base_ was sent for
    int baseSequence_ = 0, fields_ = 0, generation_ = -1, weaponEntity_ = 0;
    unsigned revision_ = 0;
    bool waiting_ = false;       // dead: what comes before we live again says nothing about the new weapon
    int fired_ = 0;              // the newest command whose effects were shown
    float lastShot_ = -1, loopUntil_ = 0;
    std::map<std::string, double> played_, echoed_;  // sounds of ours, and the server's: which came first is not to be heard twice
    double beamUntil_ = 0, beamShown_ = -1;  // the server's bolts are ours until then; when our newest one was made
    bool attacking_ = false;                 // in the newest command
    std::vector<std::pair<Vec, double>> bursts_;     // explosions shown before the server told
    std::vector<Flight> flights_;
    int nextKey_ = 1 << 24;
    int acknowledged_ = 0, stamp_ = 0, solidsAt_ = -1;
    double clock_ = 0, last_ = 0, ahead_ = 0, trip_ = 0.05;
    Solids solids_;
    CsqcFrame in_;
    CsqcView out_;
    std::vector<CsqcSound> sounds_;
};

}  // namespace qw

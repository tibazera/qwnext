// The game as the server's CSQC module sees it: models, traces, our commands, the player's physics, the scene, sounds.
// Behaviour follows ezQuake's src/csqc_client.c and csqc_builtins.c (GPLv2+). See docs/modulos/csqc.md.
#pragma once
#include <functional>
#include <map>
#include <memory>
#include <optional>
#include <utility>
#include <array>
#include <string>
#include <vector>

#include "client/live.h"
#include "client/motion.h"
#include "client/scene.h"
#include "csqc/module.h"
#include "fs/vfs.h"
#include "proto/svc.h"
#include "world/pmove.h"

namespace qw {

// What the engine knows at the start of a frame.
struct CsqcFrame {
    const Motion* motion = nullptr;
    float origin[3] = {0, 0, 0}, velocity[3] = {0, 0, 0};  // the player as the engine predicts them, stairs not smoothed
    bool onground = false;
    float angles[3] = {0, 0, 0};  // where we look
    int track = -1;               // the slot followed, ours while playing
    int width = 0, height = 0;
    bool game = true;             // no menu open
};

// What the module made of it.
struct CsqcView {
    bool drawn = false;                              // it asked for a scene; else the engine's own is drawn whole
    bool engineEntities = false, engineWeapon = false;
    bool moved = false, turned = false;              // it says where the player is seen from, where the view looks
    float origin[3] = {0, 0, 0}, velocity[3] = {0, 0, 0}, angles[3] = {0, 0, 0};  // the eye is 22 above origin
    std::vector<SceneEntity> entities, weapons;      // weapons: origin forward, left and up of the eye
    std::vector<SceneLight> lights;
    struct Trail { int key; uint32_t flags; float from[3], to[3]; };  // flags as MdlModel::flags; the key is one flight's
    std::vector<Trail> trails;
    int weaponModel = 0, weaponFrame = 0;            // with engineWeapon: this precached one is in hand instead of what the server says
};

struct CsqcSound {
    int entity = 0, channel = 0;  // numbers the server never uses
    std::string name;             // empty: stop what plays there
    float volume = 1, attenuation = 1, pos[3] = {0, 0, 0};
};

// Whoever predicts the server's game for us: its own module (CsqcHost) or our knowledge of KTX (EzPredictor).
class GameSide {
public:
    virtual ~GameSide() = default;
    virtual bool ok() const = 0;
    virtual void packet(int acknowledged, double now) = 0;  // before it is parsed
    virtual void command(int sequence, Usercmd& c, int msec, double now) = 0;  // before it is sent; it may be changed
    virtual void resent(int /*sequence*/, const Usercmd&) {}  // the server runs that command turned to this
    virtual const CsqcView& frame(const CsqcFrame& f, const PendingMoves& moves) = 0;
    virtual bool heard(int entity, int channel, const std::string& name, float volume, float attenuation, const float pos[3]) = 0;  // true: it played already
    virtual std::vector<CsqcSound> takeSounds() = 0;
    virtual std::vector<Collision::Physent> lifts() const { return {}; }  // the solid brush models it moves
};

class CsqcHost : public GameSide {
public:
    // Throws csqc::VmError when the file is no module. p, files and cvar outlive the host.
    CsqcHost(const std::vector<uint8_t>& file, SvcParser& p, const Vfs& files, const Collision* world, std::function<std::string(const std::string&)> cvar);

    csqc::Module& module() { return m_; }
    bool ok() const override { return m_.ok(); }
    bool start() { publish(p_.now); cvars(); return m_.start(); }
    void packet(int acknowledged, double now) override { acknowledged_ = acknowledged; publish(now); }  // before it is parsed
    // Before a command is sent; the module may change it.
    void command(int sequence, Usercmd& c, int msec, double now) override;
    void resent(int sequence, const Usercmd& c) override { if (Command& mine = commands_[sequence & kUpdateMask]; mine.sequence == sequence) mine.cmd = c; }
    const CsqcView& frame(const CsqcFrame& f, const PendingMoves& moves) override;
    bool heard(int entity, int channel, const std::string& name, float volume, float attenuation, const float pos[3]) override;  // the module takes this sound of the server's
    std::vector<CsqcSound> takeSounds() override { return std::exchange(sounds_, {}); }
    std::vector<Collision::Physent> lifts() const override {
        std::vector<Collision::Physent> to;
        std::vector<int> of;
        addBrushes(to, of, 0);
        return to;
    }

private:
    struct Command { int sequence = 0; Usercmd cmd; float ms = 0; };
    struct Model { float mins[3] = {0, 0, 0}, maxs[3] = {0, 0, 0}; int flags = 0; bool found = false; };

    void addBuiltins();
    void publish(double now);
    void cvars();  // autocvar_NAME globals follow the settings
    int modelIndex(const std::string& name);
    const std::string& modelName(int index) const;
    const Model& model(const std::string& name);
    void setModel(int ent, int index, const std::string& name);
    void link(int ent);
    void climb();  // the eye goes up stairs more slowly than the feet
    int brush(int ent) const;  // the map's submodel a solid entity of the module is made of, or 0
    void addBrushes(std::vector<Collision::Physent>& to, std::vector<int>& ents, int skip) const;
    void trace(const std::array<float, 3>& from, const std::array<float, 3>& to, const std::array<float, 3>* mins, const std::array<float, 3>* maxs, int skip);
    bool inputState(int sequence);
    void physics(int ent);
    void addEntity(int ent, bool predraw);
    void seen(int ent);
    void property(csqc::Vm& vm);
    void sound(int entity, int channel, std::string name, float volume, float attenuation, const std::array<float, 3>& pos);
    std::array<float, 3> entityState(int number, int field) const;

    csqc::Module m_;
    csqc::Vm& vm_;
    SvcParser& p_;
    const Vfs& files_;
    const Collision* world_;
    std::function<std::string(const std::string&)> cvar_;
    std::map<std::string, int, std::less<>> globals_, fields_;
    int fOrigin_, fMins_, fMaxs_, fAbsmin_, fAbsmax_, fSolid_, fModelindex_, fOwner_;  // looked up all the time
    int g(const char* name);  // offset of a global; -1 when the module has none
    int e(const char* name);  // the same for a field

    std::vector<std::string> own_{""};  // models the server did not name: index -n
    std::map<std::string, Model> models_;
    std::vector<std::string> particles_{""};
    std::array<Command, kUpdateBackup> commands_{};
    Command held_;
    int acknowledged_ = 0, track_ = -1;
    double began_ = -1, last_ = 0;
    double clock_ = 0, cvarsAt_ = 0;
    int stamp_ = 0;            // stat 17: the server's clock, in milliseconds
    double ahead_ = 0;         // that clock minus ours, without the network's jitter
    bool inFrame_ = false;
    CsqcFrame in_;
    CsqcView out_;
    Stairs stairs_;
    float dt_ = 0;             // how long this frame is
    bool climbed_ = false;
    int rideOn_ = 0;           // the module's entity the player stood on in the last frame, and its height then
    float rideZ_ = 0;
    Solids solids_;
    int solidsAt_ = -1;
    struct Flight { int key; std::array<float, 3> at; };
    std::map<int, Flight> flights_;
    int nextFlight_ = 1 << 24;
    std::vector<CsqcSound> sounds_;
};

}  // namespace qw

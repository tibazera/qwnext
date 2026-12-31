// Server-to-client message decoder and the world state it updates.
// It knows nothing about where the bytes came from (netchan, demo), per T19.
#pragma once
#include <array>
#include <deque>
#include <cstdint>
#include <functional>
#include <map>
#include <string>
#include <vector>

#include "proto/msg.h"
#include "proto/protocol.h"

namespace qw {
struct Beam;
class MsgReader;

// Who reads what the server says to its client-side game (svc_fte_csqcentities and the like).
class GameStream {
public:
    virtual ~GameStream() = default;
    virtual bool updateEntity(int number, MsgReader& r) = 0;  // false: the rest of the packet cannot be read
    virtual void removeEntity(int number) = 0;
    virtual bool event(MsgReader& r) = 0;
    virtual bool tempEntity(MsgReader& r) = 0;  // true: taken; false: nothing was read
    virtual bool turned(const float /*angles*/[3]) { return false; }  // svc_setangle; true: the view is not to be turned
    virtual void setup(MsgReader&) {}           // svc_ezcsqc_setup
    virtual bool ownBeam(const Beam&) { return false; }         // true: shown already
    virtual bool exploded(const float /*pos*/[3]) { return false; }
};

struct EntityState {
    int number = 0;
    int flags = 0;
    int modelindex = 0, frame = 0, colormap = 0, skinnum = 0, effects = 0;
    float origin[3] = {0, 0, 0};
    float angles[3] = {0, 0, 0};
    int trans = 255;
    uint8_t colourmod[3] = {32, 32, 32};
};

inline constexpr int kPfDead = 1 << 9, kPfOnGround = 1 << 22, kPfSolid = 1 << 23;  // PlayerState::flags (PF_*); the last two need kZExtPfOnGround, kZExtPfSolid
inline constexpr int kPfPmcShift = 11, kPfPmcMask = 7;  // how the player moves (PMC_*, needs kZExtPmType): 0 normal, 1 normal with jump held, 4 fly, the rest: not by himself

struct PlayerState {
    int flags = 0, frame = 0, msec = 0, modelindex = 0, skinnum = 0, effects = 0, weaponframe = 0, alpha = 255;
    float origin[3] = {0, 0, 0};
    float velocity[3] = {0, 0, 0};
    float viewangles[3] = {0, 0, 0};  // from the PF_COMMAND usercmd; 0 when the server did not send one
    int16_t move[3] = {0, 0, 0};      // forward, side and up of that usercmd
    int weapon = 0;                    // which of SvcParser::vwep is in the hands (vw_index), 0 = the body carries its own
    int sequence = 0;                  // incoming sequence of the packet that carried this state
};

// Replacement-delta (FTE_PEXT2_REPLACEMENTDELTAS) entity: the fields we use. Numbers 1 to kMaxClients are the players,
// ourselves included: there is no svc_playerinfo then, and parseRdEntities copies them into playerStates.
// Everything else on the wire is decoded and dropped.
struct RdEntity {
    int number = 0;  // 0 = slot empty
    float origin[3]{}, angles[3]{};
    int modelindex = 0, modelindex2 = 0, frame = 0, skinnum = 0, colormap = 0;
    uint32_t effects = 0;
    uint8_t pmovetype = 0;                    // RD_MOVETYPE_*, 64 = jump held, 128 = on ground
    int16_t move[3]{}, velocity[3]{};         // players: the last command; units per second times 8
    float view[3]{};                          // players: the angles they look at (the wire has the pitch divided by -3)
    int msec = 0, weaponframe = 0, alpha = 255;
    bool solid = false;
};
inline constexpr int kRdMaxEdicts = 32768;  // ezQuake CL_MAX_EDICTS

// Sets key to value in a \\key\\value userinfo string (svc_setinfo); an empty value removes the key.
// Like Info_SetValueForKey: a key or value with a backslash or quote, or one past 63 bytes, is refused, and so is a
// result past kMaxInfoString; a refused update leaves info as it was. Returns whether it applied.
constexpr size_t kMaxInfoString = 196;
bool setInfoKey(std::string& info, const std::string& key, const std::string& value);

struct PlayerInfo {
    int userid = 0, frags = 0, ping = 0, pl = 0;
    double entered = 0;  // SvcParser::now when the player joined
    std::string userinfo;
};

struct Frame {
    int deltaSequence = -1;          // set by the sender of the matching clc_move
    int sequence = 0;                // full incoming sequence this frame came from
    bool valid = false;
    std::vector<EntityState> entities;
};

// Events the session reacts to. All are optional.
// One svc_download. Classic: size/percent/data (size -1 = not found).
// Chunked (FTE_PEXT_CHUNKEDDOWNLOADS): chunk < 0 announces the file (total < 0 = refused),
// otherwise `data` is block `chunk`, always kChunkSize bytes (zero padded at the end).
struct DownloadMsg {
    bool chunked = false;
    int size = 0, percent = 0;          // classic
    int chunk = 0, total = 0;           // chunked
    std::string name;                   // chunked announcement
    const uint8_t* data = nullptr;
    size_t len = 0;
};
inline constexpr int kChunkSize = 1024;

struct SvcEvents {
    std::function<void(const std::string&)> stufftext;
    std::function<void(int level, const std::string&)> print;
    std::function<void()> serverdata;
    std::function<void(int next)> soundlistDone;   // next != 0 means "ask for more from index next"
    std::function<void(int next)> modellistDone;
    std::function<void(const std::string&)> disconnect;
    std::function<void(const DownloadMsg&)> download;
};

// TE_LIGHTNING1..3 (QW CL_ParseBeam): drawn as progs/bolt*.mdl segments until endTime.
struct Beam {
    int entity = 0, type = 0;  // type 1..3 = bolt.mdl, bolt2.mdl, bolt3.mdl
    float start[3] = {0, 0, 0}, end[3] = {0, 0, 0};
    double endTime = -1;
};

// A particle temp entity (spike and gun impacts, blood, explosions, teleport, lava splash) for the client to draw.
struct TempEvent {
    int type = 0, count = 1;  // QW TE_* number; count for TE_GUNSHOT / TE_BLOOD
    float pos[3] = {0, 0, 0};
    double time = 0;          // SvcParser::now when it arrived
};

// ezQuake's r_explosiontype on a TE_EXPLOSION: 0 all of it, 1 only the fireball, 2 teleport splash, 3 lightning blood, 4 blood,
// 5 gunshots, 6 blob, 9 only the particles, 10 nothing. Other events stay as they are; type -1 = draw none.
inline TempEvent asExplosion(TempEvent e, int kind) {
    if (e.type != 3) return e;
    switch (kind) {
        case 1: case 10: e.type = -1; break;
        case 2: e.type = 11; break;
        case 3: e.type = 13; break;
        case 4: e.type = 12; e.count = 32; break;
        case 5: e.type = 2; e.count = 14; break;
        case 6: e.type = 4; break;
        default: break;  // 7 (big) and 8 are looks of our own explosion; Quake's squares draw them as 0
    }
    return e;
}

class SvcParser {
public:
    explicit SvcParser(SvcEvents ev) : ev_(std::move(ev)) {}

    Extensions ext;          // effective, from svc_serverdata
    Extensions announced = kSupported;  // what we offered; the server may not enable more
    int zext() const;        // Z_EXT bits both sides agreed on (serverinfo *z_ext)
    int servercount = 0;
    int playernum = 0;
    void ownRole(int slot);  // our own userinfo changed: a server turns a spectator into a player ("join") without a new signon
    bool spectator = false;
    std::string gamedir, levelname;
    std::vector<std::string> models{""}, sounds{""};
    bool allModels = false;  // the last message of the list has come
    std::string centerprint;     // the newest svc_centerprint text (raw Quake chars)
    // svc_damage: what our player lost, to armour and to health; and the "bf" of an item taken. Counts of all ever seen.
    int damageArmor = 0, damageBlood = 0;
    float damageFrom[3] = {0, 0, 0};
    uint64_t choked = 0;  // answers that the server held back, for our rate
    uint64_t damageCount = 0, bonusCount = 0;
    uint64_t kickCount = 0;  // svc_smallkick and svc_bigkick: our own shots
    bool kickBig = false;
    uint64_t centerprintCount = 0;  // bumps on each one, so readers see repeats of the same text
    std::array<std::string, 64> lightstyles;  // svc_lightstyle patterns ("m" = normal); index >= 64 ignored
    std::map<std::string, std::string> serverinfo;
    std::array<PlayerInfo, kMaxClients> players{};
    std::array<PlayerState, kMaxClients> playerStates{};
    std::array<int, 32> stats{};
    // MVD: everybody's own (dem_stats says whose). `stats` is then a copy of the watched player's.
    std::array<std::array<int, 32>, kMaxClients> playerStats{};
    int statsOf = -1;  // whose the message being parsed carries, -1 = simply ours
    bool forOthers = false;  // the message being parsed went to somebody who is not watched: no centerprint, prints, tints
    int watched() const { return watched_; }
    void watch(int slot) {
        watched_ = slot;
        if (mvd && slot >= 0 && slot < kMaxClients) stats = playerStats[slot];
    }
    // KTX's //tinfo: what a team mate has, some times a second.
    struct TeamInfo {
        double when = -1e9;
        float at[3] = {0, 0, 0};
        int health = 0, armor = 0, items = 0;
        std::array<int, 4> counts{};  // shells, nails, rockets, cells
        std::string nick;             // "" = the player's name
    };
    std::array<TeamInfo, kMaxClients> teamInfo{};
    // KTX's "//wps CLIENT WEAPON ATTACKS HITS", for who has "wpsx" in the userinfo: axe sg ssg ng sng gl rl lg.
    struct WeaponStat { int attacks = 0, hits = 0; bool operator==(const WeaponStat&) const = default; };
    std::array<std::array<WeaponStat, 8>, kMaxClients> weaponStats{};
    bool readWeaponStats(const std::string& line);
    bool readQtvUser(const std::string& line);  // "//qul ACTION ID "NAME"": who watches this game over QTV
    std::map<int, std::string> qtvUsers;
    bool readTeamInfo(const std::string& line);  // "//tinfo CLIENT X Y Z HEALTH ARMOR ITEMS "NICK" SHELLS NAILS ROCKETS CELLS"
    // KTX's "//spi SPECTATOR PLAYER": whom each spectator follows, -1 = nobody or not told.
    std::array<int, kMaxClients> following = [] { std::array<int, kMaxClients> a; a.fill(-1); return a; }();
    bool readSpectatorInfo(const std::string& line);
    // Damage the watched player did to another: KTX's "//ktx di" before a match, the hidden messages of an MVD.
    struct DamageDone { float at[3] = {0, 0, 0}; int damage = 0; bool splash = false, team = false; double when = 0; };
    std::deque<DamageDone> damageDone;  // the newest kMaxDamageDone
    uint64_t damageDoneCount = 0;
    static constexpr size_t kMaxDamageDone = 15;
    bool readDamageDone(const std::string& line);           // "//ktx di X Y Z DEATHTYPE DAMAGE SPLASH TEAM"
    void readHidden(const uint8_t* data, size_t len);       // the payload of a dem_multiple to nobody
    void addDamageDone(const DamageDone& d);
    // Every stat as the CSQC module asks for it (getstatf, getstats): the server may send up to 256, as numbers or text.
    std::array<float, 256> statNumbers{};
    std::map<int, std::string> statTexts;
    GameStream* csqc = nullptr;  // the running module or our own predictor, owned by the session
    std::array<float, 10> movevars{800, 100, 320, 500, 10, 0.7f, 10, 4, 4, 1};  // svc_serverdata: gravity .. entgravity
    float setAngles[3] = {0, 0, 0};  // the last svc_setangle (spawn, teleport): a player's own view snaps to it
    int turnKind = 0;                // with kMvdLagTeleport, why the last one came: 1 a teleporter, 2 a respawn
    uint64_t setAngleCount = 0;      // svc_setangle messages seen
    bool paused = false;             // svc_setpause: nothing moves until it ends
    bool intermission = false;       // svc_intermission: the match is over, the view is here until the next map
    float intermissionOrigin[3] = {0, 0, 0}, intermissionAngles[3] = {0, 0, 0};
    double now = 0;  // the caller's clock for the message being parsed (demo time, or seconds of the session)
    std::array<Beam, 32> beams{};  // MAX_BEAMS
    struct Explosion { float pos[3]; double start = -1; };
    // MVD playback (set by DemoPlayer): playerinfo is a delta on the player's last state (DF_ bits) and
    // deltapacketentities always builds on the previous frame (ezQuake cls.mvdplayback).
    bool mvd = false;
    std::array<Explosion, 16> explosions{};  // TE_EXPLOSION sprites (CL_AllocExplosion), 10 frames per second
    std::array<double, kMaxClients> muzzleFlash = muzzleUnset();  // per player slot: time of the last svc_muzzleflash (light 0.1 s)
    static std::array<double, kMaxClients> muzzleUnset() { std::array<double, kMaxClients> a; a.fill(-1); return a; }
    std::deque<TempEvent> tempEvents;  // the newest kMaxTempEvents; readers keep tempEventCount to know what is new
    uint64_t tempEventCount = 0;       // every event ever added (not reset by serverdata)
    static constexpr size_t kMaxTempEvents = 256;
    void addTempEvent(const TempEvent& e) {
        tempEvents.push_back(e);
        if (tempEvents.size() > kMaxTempEvents) tempEvents.pop_front();
        ++tempEventCount;
    }
    void addEffect(int type, const float pos[3], double when);  // a position-only temp entity (TE_*), as if it arrived then
    void addBeam(const Beam& b);
    // svc_sound / svc_stopsound, newest kMaxSoundEvents (readers keep soundEventCount), and the map's looping sounds.
    struct SoundEvent {
        int entity = 0, channel = 0;
        int sound = 0;  // index into sounds; -1 = svc_stopsound for entity/channel
        float volume = 1, attenuation = 1, pos[3] = {0, 0, 0};
        const char* local = nullptr;  // KTX countdown, sent as a play command outside the precache
    };
    struct StaticSound { int sound = 0; float volume = 1, attenuation = 1, pos[3] = {0, 0, 0}; };
    std::deque<SoundEvent> soundEvents;
    uint64_t soundEventCount = 0;
    static constexpr size_t kMaxSoundEvents = 256;
    std::vector<StaticSound> staticSounds;  // svc_spawnstaticsound, cleared by serverdata
    void addSoundEvent(const SoundEvent& e) {
        soundEvents.push_back(e);
        if (soundEvents.size() > kMaxSoundEvents) soundEvents.pop_front();
        ++soundEventCount;
    }
    std::array<Frame, kUpdateBackup> frames{};
    int validSequence = 0;
    std::vector<EntityState> baselines = std::vector<EntityState>(kMaxEdicts);
    std::vector<EntityState> statics;  // svc_spawnstatic (torches, flames): drawn for the whole map, cleared by serverdata
    static constexpr int kMaxStaticEntities = 4096;  // ezQuake csqc MAX_STATIC_ENTITIES
    int playerModel = 0;
    // The weapons in the hands of the players (ZQ_VWEP): the body without any, then one model for each vw_index ("-" shows
    // none). Empty: the bodies carry their own, as in Quake.
    std::vector<std::string> vwep;
    void readVwep(const std::string& line);  // "//vwep vwplayer w_axe w_shot..."
    // Replacement deltas: persistent state, replaced only by complete frames.
    std::vector<RdEntity> rdEntities, rdBaselines;  // rdEntities: up to the highest number seen; baselines: kRdMaxEdicts on first use
    bool rdValid = false;                           // a reset-world marker arrived
    float rdTime = 0;
    uint64_t rdResets = 0;  // reset-world markers seen: a frame with one needs nothing from before
    void setServerinfo(std::string info);  // "\\key\\value...", quoted or not: replaces it all (CL_FullServerinfo_f)
    int rdLive() const;                             // entities present in the current frame     // precache index of progs/player.mdl, the default player model
    uint64_t counts[256] = {};
    uint64_t entityFlushes = 0;
    // Every svc_stufftext of the last parsed message: byte range [start, end) and its text,
    // so a demo writer can rewrite them.
    struct Stuff { size_t start, end; std::string text; };
    std::vector<Stuff> stuffs;
    // Byte ranges of the svc_download messages of the last parsed message (kept out of demos).
    std::vector<std::pair<size_t, size_t>> downloads;

    // Decodes one server message (the payload after the netchan header).
    // Throws BadRead or ProtocolError on anything it cannot decode.
    void parse(MsgReader& r, int incomingSequence, int outgoingSequence);
    int lastSequence = 0;  // incoming sequence of the packet being (or last) parsed

private:
    void parseServerData(MsgReader& r);
    void parseList(MsgReader& r, bool models, bool shortCount);
    void parseBaseline(MsgReader& r, EntityState& es);
    void parseDelta(MsgReader& r, const EntityState& from, EntityState& to, int bits);
    void parsePacketEntities(MsgReader& r, bool delta, int incomingSequence, int outgoingSequence);
    void flushEntityPacket(MsgReader& r);
    void parsePlayerinfo(MsgReader& r);
    void parseTempEntity(MsgReader& r);
    void parseCsqcEntities(MsgReader& r, bool sized);
    int watched_ = -1;
    void setStat(int i, float x, int whole) {
        const bool small = i < static_cast<int>(stats.size());
        if (statsOf >= 0 && small) playerStats[statsOf % kMaxClients][i] = whole;
        if (statsOf >= 0 && statsOf != watched_) return;
        statNumbers[i] = x;
        if (small) stats[i] = whole;
    }
    void parseSound(MsgReader& r);
    void parseSoundExtended(MsgReader& r);
    void addStatic(const EntityState& e);
public:
    // Also used for the OOB "\\chunk" packets, which carry an svc_download body.
    void parseDownload(MsgReader& r);
private:
    void parseRdState(MsgReader& r, RdEntity& out, const RdEntity* old, const RdEntity* base, int number);
    void parseRdEntities(MsgReader& r, int incomingSequence);
    bool rd() const { return ext.fte2 & kFte2ReplacementDeltas; }
    int readEntityRef(MsgReader& r) const;  // RD: 15 bits or 15+8; otherwise a short
    float rdCoord(MsgReader& r) const { return (ext.mvd1 & kMvdFloatCoords) ? r.f32() : r.coord(); }
    void setCoordSizes(MsgReader& r) const;

    SvcEvents ev_;
};

struct ProtocolError : std::runtime_error {
    using std::runtime_error::runtime_error;
};

}  // namespace qw

// QuakeWorld protocol 28 constants and the extension bits QWNext speaks.
// Values match qwprot/src/protocol.h (MVDSV, ezQuake).
#pragma once
#include <cstdint>

namespace qw {

inline constexpr int kProtocolVersion = 28;
inline constexpr uint32_t kProtoFTE = 'F' | 'T' << 8 | 'E' << 16 | 'X' << 24;
inline constexpr uint32_t kProtoFTE2 = 'F' | 'T' << 8 | 'E' << 16 | '2' << 24;
inline constexpr uint32_t kProtoMVD1 = 'M' | 'V' << 8 | 'D' << 16 | static_cast<uint32_t>('1') << 24;

inline constexpr int kMaxClients = 32;
inline constexpr int kMaxEdicts = 2048;
inline constexpr int kUpdateBackup = 64;
inline constexpr int kUpdateMask = kUpdateBackup - 1;

// FTE_PEXT_*
inline constexpr uint32_t kFteTrans = 0x00000008;
inline constexpr uint32_t kFteAccurateTimings = 0x00000040;  // STAT_TIME (the server's clock) with every packet
inline constexpr uint32_t kFteHlbsp = 0x00000200;
inline constexpr uint32_t kFteModelDbl = 0x00001000;
inline constexpr uint32_t kFteEntityDbl = 0x00002000;
inline constexpr uint32_t kFteEntityDbl2 = 0x00004000;
inline constexpr uint32_t kFteFloatCoords = 0x00008000;
inline constexpr uint32_t kFteColourMod = 0x00080000;
inline constexpr uint32_t kFteSpawnStatic2 = 0x00400000;
inline constexpr uint32_t kFte256PacketEntities = 0x01000000;
inline constexpr uint32_t kFteSoundDbl = 0x00000080;
inline constexpr uint32_t kFteTeBullet = 0x00000400;
inline constexpr uint32_t kFteCsqc = 0x40000000;
inline constexpr uint32_t kFteChunkedDownloads = 0x20000000;  // temp entities 14, 15, 17-21 (decoded unconditionally)
// FTE_PEXT2_*
inline constexpr uint32_t kFte2ReplacementDeltas = 0x00000008;
// MVD_PEXT1_*
inline constexpr uint32_t kMvdFloatCoords = 1u << 0;
inline constexpr uint32_t kMvdLagTeleport = 1u << 1;  // svc_setangle says why; the server turns the commands on their way
inline constexpr uint32_t kMvdEzcsqc = 1u << 10;  // the weapons and what flies, for a client that predicts them itself
// Z_EXT_*
inline constexpr int kZExtPmType = 1 << 0, kZExtPmTypeNew = 1 << 1, kZExtViewHeight = 1 << 2,
                     kZExtServerTime = 1 << 3, kZExtPitchLimits = 1 << 4, kZExtJoinObserve = 1 << 5,
                     kZExtPfOnGround = 1 << 6, kZExtVwep = 1 << 7, kZExtPfSolid = 1 << 8;
inline constexpr int kClientZExt = kZExtPmType | kZExtPmTypeNew | kZExtViewHeight | kZExtServerTime |
                                   kZExtPitchLimits | kZExtJoinObserve | kZExtPfOnGround | kZExtVwep | kZExtPfSolid;

struct Extensions {
    uint32_t fte = 0, fte2 = 0, mvd1 = 0;
};

// What this build can decode. Only these bits are ever announced (spec 05, section 3).
inline constexpr Extensions kSupported{
    kFteTrans | kFteHlbsp | kFteModelDbl | kFteEntityDbl | kFteEntityDbl2 | kFteFloatCoords | kFteColourMod |
        kFteSpawnStatic2 | kFte256PacketEntities | kFteTeBullet | kFteChunkedDownloads | kFteAccurateTimings,
    kFte2ReplacementDeltas,
    kMvdFloatCoords | kMvdLagTeleport,
};

inline constexpr int kStatTime = 17;  // STAT_TIME, milliseconds

// One movement command (QW usercmd_t without msec, which whoever sends it knows).
struct Usercmd {
    float angles[3] = {0, 0, 0};  // pitch, yaw, roll in degrees
    int16_t forward = 0, side = 0, up = 0;
    uint8_t buttons = 0;  // 1 attack, 2 jump
    uint8_t impulse = 0;
    int msec = -1;  // a CSQC override for this command; -1 uses the send interval
};

enum Svc : uint8_t {
    svc_bad = 0, svc_nop = 1, svc_disconnect = 2, svc_updatestat = 3, nq_svc_time = 7, svc_sound = 6,
    svc_print = 8, svc_stufftext = 9, svc_setangle = 10, svc_serverdata = 11, svc_lightstyle = 12,
    svc_updatefrags = 14, svc_stopsound = 16, svc_damage = 19, svc_spawnstatic = 20,
    svc_fte_spawnstatic2 = 21, svc_spawnbaseline = 22, svc_temp_entity = 23, svc_setpause = 24,
    svc_centerprint = 26, svc_killedmonster = 27, svc_foundsecret = 28, svc_spawnstaticsound = 29,
    svc_intermission = 30, svc_finale = 31, svc_cdtrack = 32, svc_sellscreen = 33, svc_smallkick = 34,
    svc_bigkick = 35, svc_updateping = 36, svc_updateentertime = 37, svc_updatestatlong = 38,
    svc_muzzleflash = 39, svc_updateuserinfo = 40, svc_download = 41, svc_playerinfo = 42, svc_nails = 43,
    svc_chokecount = 44, svc_modellist = 45, svc_soundlist = 46, svc_packetentities = 47,
    svc_deltapacketentities = 48, svc_maxspeed = 49, svc_entgravity = 50, svc_setinfo = 51,
    svc_serverinfo = 52, svc_updatepl = 53, svc_nails2 = 54, svc_fte_modellistshort = 60,
    svc_fte_soundextended = 55, svc_fte_soundlistshort = 56, svc_fte_spawnbaseline2 = 66,
    // FTE messages ezQuake accepts without negotiation.
    svc_fte_effect = 74, svc_fte_effect2 = 75, svc_fte_csqcentities = 76, svc_fte_precache = 77,
    svc_fte_updatestatstring = 78, svc_fte_updatestatfloat = 79, svc_fte_cgamepacket = 83, svc_fte_cgamepacket_sized = 90,
    svc_fte_temp_entity_sized = 91, svc_fte_csqcentities_sized = 92, svc_fte_trailparticles = 80,
    svc_fte_pointparticles = 81, svc_fte_pointparticles1 = 82, svc_fte_voicechat = 84, svc_fte_updateentities = 86,
    svc_fte_spawnstaticsound2 = 94,
};

enum Clc : uint8_t { clc_nop = 1, clc_move = 3, clc_stringcmd = 4, clc_delta = 5, clc_tmove = 6 };

}  // namespace qw

// Decoders follow ezQuake's cl_parse.c / cl_ents.c / cl_tent.c field by field.
#include "client/scene.h"
#include "proto/svc.h"
#include "csqc/module.h"
#include "proto/qwchar.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>

#include <sstream>
#include <string>

namespace qw {

void SvcParser::ownRole(int slot) {
    if (mvd || slot != playernum) return;  // an MVD always watches
    const std::string info = players[slot].userinfo + "\\";
    if (info.find("\\name\\") == std::string::npos) return;  // the slot is being cleared (ezQuake's CL_ProcessUserInfo)
    spectator = info.find("\\*spectator\\1\\") != std::string::npos;
}

bool setInfoKey(std::string& info, const std::string& key, const std::string& value) {
    auto bad = [](const std::string& f) { return f.size() > 63 || f.find_first_of("\\\"") != std::string::npos; };
    if (key.empty() || bad(key) || bad(value)) return false;
    // rebuild without the key (first-wins duplicates included), then append the new pair
    std::string out;
    size_t i = 0;
    while (i < info.size() && info[i] == '\\') {
        const size_t ks = i + 1, ke = info.find('\\', ks);
        if (ke == std::string::npos) break;
        size_t ve = info.find('\\', ke + 1);
        if (ve == std::string::npos) ve = info.size();
        if (info.compare(ks, ke - ks, key) != 0) out.append(info, i, ve - i);
        i = ve;
    }
    out.append(info, i, std::string::npos);  // anything malformed past the pairs stays as it was
    if (!value.empty()) out += "\\" + key + "\\" + value;
    if (out.size() > kMaxInfoString) return false;
    info = std::move(out);
    return true;
}


namespace {
// entity update bits
constexpr int U_ORIGIN1 = 1 << 9, U_ORIGIN2 = 1 << 10, U_ORIGIN3 = 1 << 11, U_ANGLE2 = 1 << 12, U_FRAME = 1 << 13,
              U_REMOVE = 1 << 14, U_MOREBITS = 1 << 15;
constexpr int U_ANGLE1 = 1 << 0, U_ANGLE3 = 1 << 1, U_MODEL = 1 << 2, U_COLORMAP = 1 << 3, U_SKIN = 1 << 4,
              U_EFFECTS = 1 << 5, U_FTE_EVENMORE = 1 << 7;
constexpr int U_FTE_TRANS = 1 << 1, U_FTE_MODELDBL = 1 << 3, U_FTE_ENTITYDBL = 1 << 5, U_FTE_ENTITYDBL2 = 1 << 6,
              U_FTE_YETMORE = 1 << 7, U_FTE_COLOURMOD = 1 << 10;
// playerinfo flags
constexpr int PF_MSEC = 1 << 0, PF_COMMAND = 1 << 1, PF_VELOCITY1 = 1 << 2, PF_MODEL = 1 << 5, PF_SKINNUM = 1 << 6,
              PF_EFFECTS = 1 << 7, PF_WEAPONFRAME = 1 << 8, PF_DEAD = 1 << 9, PF_GIB = 1 << 10, PF_EXTRA_PFS = 1 << 15, PF_TRANS_Z = 1 << 17;
// usercmd bits
constexpr int CM_ANGLE1 = 1 << 0, CM_ANGLE3 = 1 << 1, CM_FORWARD = 1 << 2, CM_SIDE = 1 << 3, CM_UP = 1 << 4,
              CM_BUTTONS = 1 << 5, CM_IMPULSE = 1 << 6, CM_ANGLE2 = 1 << 7;
// sound
constexpr int SND_VOLUME = 1 << 15, SND_ATTENUATION = 1 << 14;
// temp entities
constexpr int TE_GUNSHOT = 2, TE_LIGHTNING1 = 5, TE_LIGHTNING2 = 6, TE_LIGHTNING3 = 9, TE_BLOOD = 12,
              TE_LIGHTNINGBLOOD = 13;

void skipCoords(MsgReader& r, int n) {
    for (int i = 0; i < n; ++i) r.coord();
}

// Delta from a null usercmd, as ezQuake's CL_ParsePlayerinfo does; keeps the view angles and the movement.
int readDeltaUsercmd(MsgReader& r, float angles[3], int16_t move[3]) {  // returns the impulse
    int bits = r.u8();
    const int angleBits[3] = {CM_ANGLE1, CM_ANGLE2, CM_ANGLE3};  // not consecutive bits; read in this order
    for (int i = 0; i < 3; ++i) angles[i] = (bits & angleBits[i]) ? r.s16() * (360.0f / 65536) : 0;
    const int moveBits[3] = {CM_FORWARD, CM_SIDE, CM_UP};
    for (int i = 0; i < 3; ++i) move[i] = static_cast<int16_t>((bits & moveBits[i]) ? r.s16() : 0);
    if (bits & CM_BUTTONS) r.u8();
    const int impulse = bits & CM_IMPULSE ? r.u8() : 0;
    r.u8();  // msec, always sent in protocol 28
    return impulse;
}

}  // namespace

int SvcParser::zext() const {
    const auto it = serverinfo.find("*z_ext");
    return it == serverinfo.end() ? 0 : std::atoi(it->second.c_str()) & kClientZExt;
}

void SvcParser::setCoordSizes(MsgReader& r) const {
    bool fc = ext.fte & kFteFloatCoords;
    r.coordSize = fc ? 4 : 2;
    r.angleSize = fc ? 2 : 1;
}

void SvcParser::parse(MsgReader& r, int incomingSequence, int outgoingSequence) {
    setCoordSizes(r);
    lastSequence = incomingSequence;
    stuffs.clear();
    downloads.clear();
    while (!r.eof()) {
        size_t cmdStart = r.pos();
        int cmd = r.u8();
        ++counts[cmd];
        switch (cmd) {
            case svc_nop: break;
            case svc_disconnect: {
                std::string why = r.eof() ? "" : r.str();
                if (ev_.disconnect) ev_.disconnect(why);
                return;
            }
            case nq_svc_time: r.f32(); break;
            case svc_print: {
                int level = r.u8();
                std::string s = r.str();
                if (ev_.print && !forOthers) ev_.print(level, s);
                break;
            }
            case svc_centerprint: {
                std::string s = r.str();
                if (!forOthers) centerprint = std::move(s), ++centerprintCount;
                break;
            }
            case svc_stufftext: {
                std::string s = r.str();
                stuffs.push_back({cmdStart, r.pos(), s});
                // Only the known KTX cues. Never run arbitrary commands from a server or a recording.
                if (!forOthers && s.starts_with("play ")) {
                    std::istringstream words(s.substr(5));
                    std::string file, extra;
                    if (words >> file && !(words >> extra)) {
                        for (const char* cue : {"items/protect2.wav", "buttons/switch04.wav", "ca/sffight.wav"}) {
                            if (file != cue) continue;
                            SoundEvent event;
                            event.local = cue;
                            event.entity = -1;
                            event.attenuation = 0;
                            addSoundEvent(event);
                        }
                    }
                }
                if (!forOthers && (s == "bf\n" || s == "bf")) ++bonusCount;
                if (s.rfind("//vwep ", 0) == 0) readVwep(s);
                if (ev_.stufftext) ev_.stufftext(s);
                break;
            }
            case svc_damage:
                if (const int armor = r.u8(), blood = r.u8(); !forOthers) damageArmor = armor, damageBlood = blood, ++damageCount;
                for (float& v : damageFrom) { const float at = r.coord(); if (!forOthers) v = at; }
                break;
            case svc_serverdata: parseServerData(r); setCoordSizes(r); break;
            case svc_setangle:  // MVD (and MVD_PEXT1_HIGHLAGTELEPORT): the player it is for comes first
            {
                const int first = mvd || (ext.mvd1 & kMvdLagTeleport) ? r.u8() : 0;
                float to[3];
                for (float& a : to) a = r.angle();
                if (!mvd && csqc && csqc->turned(to)) break;
                std::copy(to, to + 3, setAngles);
                turnKind = mvd ? 0 : first;
                ++setAngleCount;
                break;
            }
            case svc_lightstyle: {
                const uint8_t i = r.u8();
                std::string p = r.str();
                if (i < lightstyles.size()) lightstyles[i] = std::move(p);
                break;
            }
            case svc_sound: parseSound(r); break;
            case svc_stopsound: {
                const int v = r.s16();
                SoundEvent e;
                e.entity = v >> 3;
                e.channel = v & 7;
                e.sound = -1;
                addSoundEvent(e);
                break;
            }
            case svc_updatefrags: {
                int i = r.u8();
                if (i >= kMaxClients) throw ProtocolError("svc_updatefrags > MAX_CLIENTS");
                players[i].frags = r.s16();
                break;
            }
            case svc_updateping: {
                int i = r.u8();
                if (i >= kMaxClients) throw ProtocolError("svc_updateping > MAX_CLIENTS");
                players[i].ping = r.s16();
                break;
            }
            case svc_updatepl: {
                int i = r.u8();
                if (i >= kMaxClients) throw ProtocolError("svc_updatepl > MAX_CLIENTS");
                players[i].pl = r.u8();
                break;
            }
            case svc_updateentertime: {
                const int i = r.u8();
                if (i >= kMaxClients) throw ProtocolError("svc_updateentertime > MAX_CLIENTS");
                players[i].entered = now - r.f32();  // the wire has how many seconds ago
                break;
            }
            case svc_spawnbaseline: {
                int i = r.s16();
                if (i < 0 || i >= kMaxEdicts) throw ProtocolError("svc_spawnbaseline: bad entity number");
                parseBaseline(r, baselines[i]);
                break;
            }
            case svc_fte_spawnbaseline2: {
                if (rd()) {  // RD baseline: entity reference, then a full RD state
                    int n = readEntityRef(r);
                    if (n <= 0 || n >= kRdMaxEdicts) throw ProtocolError("RD baseline: bad entity number");
                    if (rdBaselines.empty()) rdBaselines.resize(kRdMaxEdicts);
                    RdEntity e;
                    parseRdState(r, e, nullptr, nullptr, n);
                    rdBaselines[n] = e;
                    break;
                }
                if (!(ext.fte & kFteSpawnStatic2)) throw ProtocolError("spawnbaseline2 without SPAWNSTATIC2");
                EntityState es;
                parseDelta(r, EntityState{}, es, r.u16());
                if (es.number >= kMaxEdicts) throw ProtocolError("spawnbaseline2: bad entity number");
                baselines[es.number] = es;
                break;
            }
            case svc_spawnstatic: {
                EntityState es;
                parseBaseline(r, es);
                addStatic(es);
                break;
            }
            case svc_fte_spawnstatic2: {
                if (rd()) {  // RD static: a state with no entity reference
                    RdEntity e;
                    parseRdState(r, e, nullptr, nullptr, 0);
                    EntityState es;
                    es.modelindex = e.modelindex; es.frame = e.frame; es.colormap = e.colormap; es.skinnum = e.skinnum; es.effects = static_cast<int>(e.effects);
                    std::copy(e.origin, e.origin + 3, es.origin);
                    std::copy(e.angles, e.angles + 3, es.angles);
                    addStatic(es);
                    break;
                }
                if (!(ext.fte & kFteSpawnStatic2)) throw ProtocolError("spawnstatic2 without SPAWNSTATIC2");
                EntityState es;
                parseDelta(r, EntityState{}, es, r.u16());
                addStatic(es);
                break;
            }
            case svc_temp_entity:
                if (!csqc || !csqc->tempEntity(r)) parseTempEntity(r);
                break;
            case svc_fte_temp_entity_sized: {
                const size_t len = r.u16(), start = r.pos();
                if (!csqc || !csqc->tempEntity(r)) parseTempEntity(r);
                r.seek(start + len);
                break;
            }
            case svc_fte_csqcentities:
            case svc_fte_csqcentities_sized: parseCsqcEntities(r, cmd == svc_fte_csqcentities_sized); break;
            case svc_fte_cgamepacket:
                if (!(ext.fte & kFteCsqc)) throw ProtocolError("game packet without CSQC");
                if (!csqc || !csqc->event(r)) r.seek(r.size());  // no length: nothing after it can be found
                break;
            case svc_fte_cgamepacket_sized: {
                const size_t len = r.u16(), start = r.pos();
                if (csqc) csqc->event(r);
                r.seek(start + len);
                break;
            }
            case svc_fte_updatestatfloat: {
                const int i = r.u8();
                const float x = r.f32();
                setStat(i, x, x > -2e9f && x < 2e9f ? static_cast<int>(x) : 0);
                break;
            }
            case svc_fte_updatestatstring: {
                const int i = r.u8();
                statTexts[i] = r.str();
                break;
            }
            case svc_killedmonster:
            case svc_foundsecret:
            case svc_sellscreen: break;
            case svc_smallkick:
            case svc_bigkick:
                if (!forOthers) ++kickCount, kickBig = cmd == svc_bigkick;
                break;
            case svc_updatestat: {
                int i = r.u8();
                int v = r.u8();
                setStat(i, static_cast<float>(v), v);
                break;
            }
            case svc_updatestatlong: {
                int i = r.u8();
                int v = r.s32();
                setStat(i, static_cast<float>(v), v);
                break;
            }
            case svc_spawnstaticsound: {
                StaticSound s;
                for (float& v : s.pos) v = r.coord();
                s.sound = r.u8();
                s.volume = r.u8() / 255.0f;
                s.attenuation = r.u8() / 64.0f;
                if (staticSounds.size() < 1024) staticSounds.push_back(s);  // ponytail: a cap far above any real map
                break;
            }
            case svc_cdtrack: r.u8(); break;
            case svc_intermission:
                for (float& v : intermissionOrigin) v = r.coord();
                for (float& v : intermissionAngles) v = r.angle();
                intermission = true;
                break;
            case svc_finale: r.str(); break;
            case svc_muzzleflash: {
                const int n = readEntityRef(r);
                if (n >= 1 && n <= kMaxClients) muzzleFlash[n - 1] = now;
                break;
            }
            case svc_fte_soundextended:
                if (!(ext.fte & kFteSoundDbl) && !rd()) throw ProtocolError("soundextended without SOUNDDBL");
                parseSoundExtended(r);
                break;
            case svc_fte_soundlistshort:
                if (!(ext.fte & kFteSoundDbl) && !rd()) throw ProtocolError("soundlistshort without SOUNDDBL");
                parseList(r, false, true);
                break;
            case svc_fte_spawnstaticsound2: {
                int flags = r.u8();
                if (flags & ~1) throw ProtocolError("spawnstaticsound2: unsupported flags");
                StaticSound s;
                for (float& v : s.pos) v = r.coord();
                s.sound = (flags & 1) ? r.u16() : r.u8();
                if (s.sound >= 4096) throw ProtocolError("spawnstaticsound2: sound index out of range");
                s.volume = r.u8() / 255.0f;
                s.attenuation = r.u8() / 64.0f;
                if (staticSounds.size() < 1024) staticSounds.push_back(s);
                break;
            }
            case svc_fte_precache:
                if (!(ext.mvd1 & kMvdEzcsqc)) { r.u16(); r.str(); }  // with that extension the number is svc_ezcsqc_setup
                else if (csqc) csqc->setup(r);
                else r.seek(r.size());  // ponytail: a demo of such a server; needs the predictor in the demo player
                break;
            case svc_fte_effect: skipCoords(r, 3); r.skip(4); break;
            case svc_fte_effect2: skipCoords(r, 3); r.skip(6); break;
            case svc_fte_trailparticles: readEntityRef(r); r.u16(); skipCoords(r, 6); break;
            case svc_fte_pointparticles: r.u16(); skipCoords(r, 6); r.u16(); break;
            case svc_fte_pointparticles1: r.u16(); skipCoords(r, 3); break;
            case svc_fte_voicechat:  // never announced; MVDs may still carry it (sender, generation, sequence, size, sound)
                r.skip(3);
                r.skip(r.u16());
                break;
            case svc_fte_updateentities:
                if (!rd()) throw ProtocolError("RD entities without negotiation");
                parseRdEntities(r, incomingSequence);
                break;
            case svc_updateuserinfo: {
                int slot = r.u8();
                if (slot >= kMaxClients) throw ProtocolError("svc_updateuserinfo > MAX_CLIENTS");
                players[slot].userid = r.s32();
                players[slot].userinfo = r.str();
                ownRole(slot);
                break;
            }
            case svc_setinfo: {
                int slot = r.u8();
                if (slot >= kMaxClients) throw ProtocolError("svc_setinfo > MAX_CLIENTS");
                const std::string key = r.str(), value = r.str();
                setInfoKey(players[slot].userinfo, key, value);  // CL_ParseSetInfo: colours and names change this way
                ownRole(slot);
                break;
            }
            case svc_serverinfo: {
                std::string k = r.str();
                serverinfo[k] = r.str();
                break;
            }
            case svc_playerinfo: parsePlayerinfo(r); break;
            case svc_nails: {
                int c = r.u8();
                r.skip(static_cast<size_t>(c) * 6);
                break;
            }
            case svc_chokecount: choked += r.u8(); break;
            case svc_modellist: parseList(r, true, false); break;
            case svc_fte_modellistshort:
                if (!(ext.fte & kFteModelDbl) && !rd()) throw ProtocolError("modellistshort without MODELDBL");
                parseList(r, true, true);
                break;
            case svc_soundlist: parseList(r, false, false); break;
            case svc_packetentities: parsePacketEntities(r, false, incomingSequence, outgoingSequence); break;
            case svc_deltapacketentities: parsePacketEntities(r, true, incomingSequence, outgoingSequence); break;
            case svc_download:
                parseDownload(r);
                downloads.emplace_back(cmdStart, r.pos());
                break;
            case svc_maxspeed: movevars[2] = r.f32(); break;  // ours alone, not everyone's
            case svc_entgravity: movevars[9] = r.f32(); break;
            case svc_setpause: paused = r.u8() != 0; break;
            default:
                throw ProtocolError("unknown server message " + std::to_string(cmd) + " at offset " +
                                    std::to_string(r.pos() - 1));
        }
    }
}

void SvcParser::parseServerData(MsgReader& r) {
    ext = {};
    for (;;) {
        uint32_t v = static_cast<uint32_t>(r.s32());
        if (v == kProtoFTE) ext.fte = static_cast<uint32_t>(r.s32());
        else if (v == kProtoFTE2) ext.fte2 = static_cast<uint32_t>(r.s32());
        else if (v == kProtoMVD1) ext.mvd1 = static_cast<uint32_t>(r.s32());
        else if (v == static_cast<uint32_t>(kProtocolVersion)) break;
        else throw ProtocolError("server returned protocol " + std::to_string(v) + ", not 28");
    }
    if ((ext.fte & ~announced.fte) || (ext.fte2 & ~announced.fte2) || (ext.mvd1 & ~announced.mvd1))
        throw ProtocolError("server enabled extensions we did not announce");
    servercount = r.s32();
    gamedir = r.str();
    if (mvd) {  // an MVD has the demo time here and watches as the last slot (ezQuake CL_ParseServerData)
        r.f32();
        playernum = kMaxClients - 1;
        spectator = true;
    } else {
        playernum = r.u8();
        spectator = playernum & 128;
        playernum &= 127;
    }
    if (playernum >= kMaxClients) throw ProtocolError("svc_serverdata: bad playernum");
    levelname = r.str();
    for (float& v : movevars) v = r.f32();
    models.assign(1, "");
    allModels = false;
    staticSounds.clear();
    statNumbers.fill(0);
    statTexts.clear();
    sounds.assign(1, "");
    for (auto& b : baselines) b = EntityState{};
    players = {};
    playerStates = {};
    playerModel = 0;
    vwep.clear();
    if (mvd) readVwep("//vwep vwplayer w_axe w_shot w_shot2 w_nail w_nail2 w_rock w_rock2 w_light");  // a recording has every weapon in its stats
    rdEntities.clear();
    rdBaselines.clear();
    rdValid = false;
    stats = {};
    playerStats = {};
    teamInfo = {};
    weaponStats = {};
    following.fill(-1);
    lightstyles = {};  // CL_ClearState: the new map sends its own
    paused = intermission = false;
    beams = {};
    tempEvents.clear();
    explosions = {};
    muzzleFlash = muzzleUnset();
    serverinfo.clear();
    for (auto& f : frames) f = Frame{};
    validSequence = 0;
    statics.clear();
    if (ev_.serverdata) ev_.serverdata();
}

void SvcParser::parseList(MsgReader& r, bool isModels, bool shortCount) {
    auto& list = isModels ? models : sounds;
    size_t n = shortCount ? r.u16() : r.u8();
    if (n >= 4096) throw ProtocolError("model/sound list cursor out of range");
    for (;;) {
        std::string s = r.str();
        if (s.empty()) break;
        ++n;
        if (n >= 4096) throw ProtocolError("model/sound list too long");
        bool wide = rd() || (isModels ? (ext.fte & kFteModelDbl) : (ext.fte & kFteSoundDbl));
        if (n >= 256 && !wide) throw ProtocolError("list exceeds 255 without MODELDBL/SOUNDDBL");
        if (list.size() <= n) list.resize(n + 1);
        list[n] = s;
        if (isModels && s == "progs/player.mdl") playerModel = static_cast<int>(n);
    }
    int next = r.u8();
    if (next) next = static_cast<int>((n & 0xff00) + static_cast<size_t>(next));
    if (isModels) {
        allModels = next == 0;
        if (ev_.modellistDone) ev_.modellistDone(next);
    } else if (ev_.soundlistDone) {
        ev_.soundlistDone(next);
    }
}

void SvcParser::parseBaseline(MsgReader& r, EntityState& es) {
    es.modelindex = r.u8();
    es.frame = r.u8();
    es.colormap = r.u8();
    es.skinnum = r.u8();
    for (int i = 0; i < 3; ++i) {
        es.origin[i] = r.coord();
        es.angles[i] = r.angle();
    }
}

void SvcParser::parseDelta(MsgReader& r, const EntityState& from, EntityState& to, int bits) {
    to = from;
    to.number = bits & 511;
    bits &= ~511;
    if (bits & U_MOREBITS) bits |= r.u8();
    int morebits = 0;
    if ((bits & U_FTE_EVENMORE) && ext.fte) {
        morebits = r.u8();
        if (morebits & U_FTE_YETMORE) morebits |= r.u8() << 8;
    }
    to.flags = bits;
    if (bits & U_MODEL) {
        to.modelindex = r.u8();
        if (morebits & U_FTE_MODELDBL) to.modelindex += 256;
    } else if (morebits & U_FTE_MODELDBL) {
        to.modelindex = r.s16();
    }
    if (bits & U_FRAME) to.frame = r.u8();
    if (bits & U_COLORMAP) to.colormap = r.u8();
    if (bits & U_SKIN) to.skinnum = r.u8();
    if (bits & U_EFFECTS) to.effects = r.u8();
    bool mfc = ext.mvd1 & kMvdFloatCoords;
    if (bits & U_ORIGIN1) to.origin[0] = mfc ? r.floatCoord() : r.coord();
    if (bits & U_ANGLE1) to.angles[0] = r.angle();
    if (bits & U_ORIGIN2) to.origin[1] = mfc ? r.floatCoord() : r.coord();
    if (bits & U_ANGLE2) to.angles[1] = r.angle();
    if (bits & U_ORIGIN3) to.origin[2] = mfc ? r.floatCoord() : r.coord();
    if (bits & U_ANGLE3) to.angles[2] = r.angle();
    if ((morebits & U_FTE_TRANS) && (ext.fte & kFteTrans)) to.trans = r.u8();
    if ((morebits & U_FTE_COLOURMOD) && (ext.fte & kFteColourMod))
        for (auto& c : to.colourmod) c = r.u8();
    if (morebits & U_FTE_ENTITYDBL) to.number += 512;
    if (morebits & U_FTE_ENTITYDBL2) to.number += 1024;
    if (to.number >= kMaxEdicts) throw ProtocolError("entity number out of range");
}

void SvcParser::flushEntityPacket(MsgReader& r) {
    ++entityFlushes;
    EntityState olde, newe;
    for (;;) {
        int word = r.u16();
        if (!word) break;
        parseDelta(r, olde, newe, word);
    }
}

void SvcParser::parsePacketEntities(MsgReader& r, bool delta, int incomingSequence, int outgoingSequence) {
    Frame& nf = frames[incomingSequence & kUpdateMask];
    nf.valid = true;
    std::vector<EntityState> empty;
    const std::vector<EntityState>* oldp = &empty;
    bool full = !delta;
    if (delta) {
        int from = r.u8();
        int oldpacket = nf.deltaSequence;
        if (mvd) from = oldpacket = incomingSequence - 1, outgoingSequence = incomingSequence;
        const Frame& base = frames[oldpacket & kUpdateMask];
        if (oldpacket <= 0 || outgoingSequence - incomingSequence >= kUpdateBackup - 1 ||
            (from & kUpdateMask) != (oldpacket & kUpdateMask) || outgoingSequence - oldpacket >= kUpdateBackup - 1 ||
            !base.valid || base.sequence != oldpacket) {
            flushEntityPacket(r);
            validSequence = 0;
            nf.valid = false;
            return;
        }
        oldp = &frames[oldpacket & kUpdateMask].entities;
    }
    validSequence = incomingSequence;
    nf.sequence = incomingSequence;
    const size_t maxEntities = 300;  // MAX_MVD_PACKET_ENTITIES, as ezQuake whatever was agreed: demos of KTX servers pass the 64 of the protocol

    std::vector<EntityState> out;
    size_t oldindex = 0;
    auto oldNum = [&] { return oldindex >= oldp->size() ? 9999 : (*oldp)[oldindex].number; };
    for (;;) {
        int word = r.u16();
        if (!word) {
            while (oldindex < oldp->size()) out.push_back((*oldp)[oldindex++]);
            break;
        }
        int newnum = word & 511;
        // Peek at the extension bytes that carry the high bits of the entity number.
        if ((word & U_MOREBITS) && (ext.fte & (kFteEntityDbl | kFteEntityDbl2))) {
            size_t save = r.pos();
            int excessive = r.u8();
            if (excessive & U_FTE_EVENMORE) {
                excessive = r.u8();
                if (excessive & U_FTE_ENTITYDBL) newnum += 512;
                if (excessive & U_FTE_ENTITYDBL2) newnum += 1024;
            }
            r.seek(save);  // peek only; parseDelta reads these bytes again
        }
        if (newnum >= kMaxEdicts) throw ProtocolError("packetentities: entity number out of range");
        while (newnum > oldNum()) {
            if (full) {
                // ezQuake flushes the rest of the packet here.
                flushEntityPacket(r);
                validSequence = 0;
                nf.valid = false;
                return;
            }
            out.push_back((*oldp)[oldindex++]);
        }
        auto skipRemoveExtra = [&] {
            if ((word & U_MOREBITS) && (ext.fte & (kFteEntityDbl | kFteEntityDbl2)))
                if (r.u8() & U_FTE_EVENMORE) r.u8();
        };
        if (newnum < oldNum()) {
            if (word & U_REMOVE) {
                skipRemoveExtra();
                if (full) {
                    flushEntityPacket(r);
                    validSequence = 0;
                    nf.valid = false;
                    return;
                }
                continue;
            }
            EntityState es;
            parseDelta(r, baselines[newnum], es, word);
            if (out.size() >= maxEntities) throw ProtocolError("packetentities: too many entities");
            out.push_back(es);
            continue;
        }
        if (newnum == oldNum()) {
            if (word & U_REMOVE) {
                skipRemoveExtra();
                ++oldindex;
                continue;
            }
            EntityState es;
            parseDelta(r, (*oldp)[oldindex], es, word);
            if (out.size() >= maxEntities) throw ProtocolError("packetentities: too many entities");
            out.push_back(es);
            ++oldindex;
        }
    }
    if (out.size() > maxEntities) throw ProtocolError("packetentities: too many entities");
    nf.entities = std::move(out);
}

void SvcParser::parsePlayerinfo(MsgReader& r) {
    int num = r.u8();
    if (num >= kMaxClients) throw ProtocolError("playerinfo: num >= MAX_CLIENTS");
    PlayerState& st = playerStates[num];
    if (mvd) {  // ezQuake CL_ParsePlayerinfo, cls.mvdplayback: DF_ bits over the last state of this player
        enum { DF_ORIGIN = 1, DF_ANGLES = 8, DF_EFFECTS = 64, DF_SKINNUM = 128, DF_DEAD = 256, DF_GIB = 512, DF_WEAPONFRAME = 1024, DF_MODEL = 2048 };
        if (st.sequence == 0 || lastSequence - st.sequence >= kUpdateBackup - 1) st = PlayerState{};  // nothing recent to build on
        st.sequence = lastSequence;
        const int df = r.u16();
        st.flags = (df & DF_DEAD ? PF_DEAD : 0) | (df & DF_GIB ? PF_GIB : 0);
        st.frame = r.u8();
        st.msec = 0;
        for (int i = 0; i < 3; ++i)
            if (df & (DF_ORIGIN << i)) st.origin[i] = rdCoord(r);
        for (int i = 0; i < 3; ++i)
            if (df & (DF_ANGLES << i)) st.viewangles[i] = r.angle16();
        if (df & DF_MODEL) st.modelindex = r.u8();
        else if (!st.modelindex) st.modelindex = playerModel;  // cl_fix_mvd: old demos never send the player model
        if (df & DF_SKINNUM) {
            st.skinnum = r.u8();
            if ((st.skinnum & 128) && (df & DF_MODEL)) {
                st.modelindex += 256;
                st.skinnum &= 127;
            }
        }
        if (df & DF_EFFECTS) st.effects = r.u8();
        if (df & DF_WEAPONFRAME) st.weaponframe = r.u8();
        return;
    }
    st = PlayerState{};
    st.sequence = lastSequence;
    int flags = r.u16();
    if (ext.fte & kFteTrans) {
        if (flags & PF_EXTRA_PFS) flags |= r.u8() << 16;
    } else {
        flags = (flags & 0x3fff) | (flags & 0xc000) << 8;
    }
    st.flags = flags;
    bool mfc = ext.mvd1 & kMvdFloatCoords;
    for (auto& o : st.origin) o = mfc ? r.floatCoord() : r.coord();
    st.frame = r.u8();
    st.msec = (flags & PF_MSEC) ? r.u8() : 0;
    if (flags & PF_COMMAND)
        if (const int held = readDeltaUsercmd(r, st.viewangles, st.move); zext() & kZExtVwep && !(flags & PF_GIB)) st.weapon = held;
    for (int i = 0; i < 3; ++i) st.velocity[i] = (flags & (PF_VELOCITY1 << i)) ? r.s16() : 0;
    // Without PF_MODEL the player uses progs/player.mdl from the precache list (ezQuake cl_ents.c).
    if (flags & PF_MODEL) st.modelindex = r.u8();
    else st.modelindex = playerModel;
    if (flags & PF_SKINNUM) {
        st.skinnum = r.u8();
        if ((st.skinnum & 128) && (flags & PF_MODEL)) {  // MODELDBL: high bit of the model index
            st.modelindex += 256;
            st.skinnum &= 127;
        }
    }
    st.effects = (flags & PF_EFFECTS) ? r.u8() : 0;
    st.weaponframe = (flags & PF_WEAPONFRAME) ? r.u8() : 0;
    if ((flags & PF_TRANS_Z) && (ext.fte & kFteTrans)) st.alpha = r.u8();
}

void SvcParser::parseCsqcEntities(MsgReader& r, bool sized) {
    if (!(ext.fte & kFteCsqc)) throw ProtocolError("CSQC entities without the extension");
    for (;;) {
        const int word = r.u16(), number = word & 0x7fff;
        if (word == 0) return;
        if (word & 0x8000) {
            if (number == 0) throw ProtocolError("CSQC: the world cannot be removed");
            if (csqc) csqc->removeEntity(number);
            continue;
        }
        const size_t len = sized ? r.u16() : 0, start = r.pos();
        const bool read = csqc && csqc->updateEntity(number, r);
        if (sized) r.seek(start + len);
        else if (!read) { r.seek(r.size()); return; }  // no length: the rest of the packet cannot be read
    }
}

void SvcParser::addBeam(const Beam& b) {
    Beam* slot = nullptr;  // the entity's own beam first (it moves with every message), else a free one
    for (Beam& o : beams)
        if (o.entity == b.entity && o.endTime >= 0) { slot = &o; break; }
    if (!slot)
        for (Beam& o : beams)
            if (o.endTime < now) { slot = &o; break; }
    if (slot) *slot = b;
}

void SvcParser::addEffect(int type, const float pos[3], double when) {
    TempEvent e;
    e.type = type;
    std::copy(pos, pos + 3, e.pos);
    e.time = when;
    addTempEvent(e);
    if (type != 3) return;  // TE_EXPLOSION also shows progs/s_explod.spr: the oldest slot goes
    Explosion* x = &explosions[0];
    for (Explosion& o : explosions)
        if (o.start < x->start) x = &o;
    std::copy(pos, pos + 3, x->pos);
    x->start = when;
}

void SvcParser::parseTempEntity(MsgReader& r) {
    // Every type ezQuake's CL_ParseTEnt accepts; the QW, FTE and DarkPlaces ones need no negotiation.
    int type = r.u8();
    switch (type) {
        case TE_LIGHTNING1:
        case TE_LIGHTNING2:
        case TE_LIGHTNING3: {
            Beam b;
            b.entity = readEntityRef(r);
            b.type = type == TE_LIGHTNING1 ? 1 : type == TE_LIGHTNING2 ? 2 : 3;
            for (float& v : b.start) v = r.coord();
            for (float& v : b.end) v = r.coord();
            b.endTime = now + 0.2;
            if (!csqc || !csqc->ownBeam(b)) addBeam(b);
            return;
        }
        case 18:  // TEQW_BEAM
            readEntityRef(r);
            skipCoords(r, 6);
            return;
        case 17: skipCoords(r, 6); return;                  // TEQW_RAILTRAIL
        case 19: skipCoords(r, 3); r.skip(2); return;       // TEQW_EXPLOSION2: palette start, length
        case TE_GUNSHOT:
        case TE_BLOOD: {  // count, position
            TempEvent e;
            e.type = type;
            e.count = r.u8();
            for (float& v : e.pos) v = r.coord();
            e.time = now;
            addTempEvent(e);
            return;
        }
        case 50:
        case 51: skipCoords(r, 3); r.skip(3); r.u8(); return;  // TEDP_BLOOD/SPARK: velocity chars, count
        case 74:
        case 77:
        case 79: skipCoords(r, 6); r.u8(); return;          // TEDP_FLAMEJET/SMOKE/TEI_PLASMAHIT
        case 52: skipCoords(r, 7); r.u16(); return;         // TEDP_BLOODSHOWER: mins, maxs, speed, count
        case 54: skipCoords(r, 9); r.u16(); r.u8(); r.u8(); skipCoords(r, 1); return;  // PARTICLECUBE
        case 55:
        case 56: skipCoords(r, 9); r.u16(); r.u8(); return;  // PARTICLERAIN/SNOW
        case 53: skipCoords(r, 3); r.skip(3); return;       // TEDP_EXPLOSIONRGB
        case 73: skipCoords(r, 3); r.skip(5); return;       // TEDP_CUSTOMFLASH
        case 76: skipCoords(r, 9); return;                  // TEDP_TEI_G3: start, end, angles
        default:
            // Position-only types: Quake 0-13, FTE 14, 15, 20, 21, DarkPlaces 57-59, 70, 72, 75, 78.
            if (type <= 15 || type == 20 || type == 21 || (type >= 57 && type <= 59) || type == 70 || type == 72 ||
                type == 75 || type == 78) {
                float pos[3];
                for (float& v : pos) v = r.coord();
                if (type <= 13 && !(type == 3 && csqc && csqc->exploded(pos))) addEffect(type, pos, now);  // the Quake ones get drawn
                return;
            }
            throw ProtocolError("unknown temp entity " + std::to_string(type));
    }
}

void SvcParser::parseDownload(MsgReader& r) {
    // ezQuake CL_ParseDownload / CL_ParseChunkedDownload.
    DownloadMsg d;
    if (ext.fte & kFteChunkedDownloads) {
        d.chunked = true;
        d.chunk = r.s32();
        if (d.chunk < 0) {
            d.total = r.s32();
            d.name = r.str();
        } else {
            d.len = kChunkSize;
            d.data = r.data() + r.pos();
            r.skip(kChunkSize);
        }
    } else {
        d.size = r.s16();
        d.percent = r.u8();
        if (d.size < -1 || d.percent > 100) throw ProtocolError("svc_download: bad size or percent");
        if (d.size > 0) {
            d.len = static_cast<size_t>(d.size);
            d.data = r.data() + r.pos();
            r.skip(d.len);
        }
    }
    if (ev_.download) ev_.download(d);
}

void SvcParser::addStatic(const EntityState& e) {
    if (statics.size() >= kMaxStaticEntities) throw ProtocolError("too many static entities");
    statics.push_back(e);
}

int SvcParser::readEntityRef(MsgReader& r) const {
    if (!rd()) return r.s16();
    unsigned n = r.u16();
    if (n & 0x8000) n = ((n & 0x7fff) << 8) | r.u8();
    return static_cast<int>(n);
}

void SvcParser::parseSoundExtended(MsgReader& r) {
    unsigned flags = r.u8();
    if (rd() && (flags & 4)) {  // FTESND_MOREFLAGS: prefix-length integer of the high flags
        unsigned first = r.u8(), count = 0, mask = 128;
        while (mask && (first & mask)) { first -= mask; ++count; mask >>= 1; }
        unsigned more = first;
        while (count--) {
            unsigned next = r.u8();
            if (more > 255) throw ProtocolError("soundextended: unsupported flags");
            more = (more << 8) | next;
        }
        flags |= more << 8;
    }
    unsigned allowed = 1 | 2 | 8 | 16 | (rd() ? (4u | 64 | 128 | 256 | 512 | 1024 | 8192 | 16384 | 32768) : 0u);
    if (flags & ~allowed) throw ProtocolError("soundextended: unsupported flags " + std::to_string(flags));
    SoundEvent e;
    if (flags & 1) e.volume = r.u8() / 255.0f;
    if (flags & 2) e.attenuation = r.u8() / 64.0f;
    if (flags & 128) r.u8();      // pitch
    if (flags & 64) r.s16();      // time offset
    if (flags & 256) r.skip(6);   // velocity
    int ent;
    if (flags & 8) {              // NQSND_LARGEENTITY
        ent = rd() ? readEntityRef(r) : r.u16();
        e.channel = r.u8();
    } else {
        ent = r.u16();
        e.channel = ent & 7;
        ent >>= 3;
    }
    int sound = (flags & 16) ? r.u16() : r.u8();
    for (float& v : e.pos) v = r.coord();
    if (ent >= kRdMaxEdicts || sound >= 4096) throw ProtocolError("soundextended: bad entity or sound");
    e.entity = ent;
    e.sound = sound;
    addSoundEvent(e);
}

void SvcParser::parseRdState(MsgReader& r, RdEntity& out, const RdEntity* old, const RdEntity* base, int number) {
    // Mirrors ezQuake CL_RD_ReadState: decode fully, then commit.
    constexpr unsigned UF_FRAME = 1u << 0, UF_ORIGINXY = 1u << 1, UF_ORIGINZ = 1u << 2, UF_ANGLESXZ = 1u << 3,
                       UF_ANGLESY = 1u << 4, UF_EFFECTS = 1u << 5, UF_PREDINFO = 1u << 6, UF_EXTEND1 = 1u << 7,
                       UF_RESET = 1u << 8, UF_16BIT = 1u << 9, UF_MODEL = 1u << 10, UF_SKIN = 1u << 11,
                       UF_COLORMAP = 1u << 12, UF_SOLID = 1u << 13, UF_FLAGS = 1u << 14, UF_EXTEND2 = 1u << 15,
                       UF_ALPHA = 1u << 16, UF_SCALE = 1u << 17, UF_BONEDATA = 1u << 18, UF_DRAWFLAGS = 1u << 19,
                       UF_TAGINFO = 1u << 20, UF_LIGHT = 1u << 21, UF_TRAILEFFECT = 1u << 22, UF_EXTEND3 = 1u << 23,
                       UF_COLORMOD = 1u << 24, UF_GLOW = 1u << 25, UF_FATNESS = 1u << 26, UF_MODELINDEX2 = 1u << 27,
                       UF_GRAVITYDIR = 1u << 28, UF_EFFECTS2_OLD = 1u << 29, UF_UNUSED1 = 1u << 30,
                       UF_EXTEND4 = 1u << 31;
    unsigned bits = r.u8();
    if (bits & UF_EXTEND1) bits |= unsigned(r.u8()) << 8;
    if (bits & UF_EXTEND2) bits |= unsigned(r.u8()) << 16;
    if (bits & UF_EXTEND3) bits |= unsigned(r.u8()) << 24;
    if (bits & (UF_BONEDATA | UF_UNUSED1 | UF_EXTEND4)) throw ProtocolError("RD: unsupported entity bits");
    RdEntity e = (bits & UF_RESET) && base ? *base : !(bits & UF_RESET) && old ? *old : RdEntity{};
    e.number = number;
    bool wide = bits & UF_16BIT;
    if (bits & UF_FRAME) e.frame = wide ? r.u16() : r.u8();
    if (bits & UF_ORIGINXY) { e.origin[0] = rdCoord(r); e.origin[1] = rdCoord(r); }
    if (bits & UF_ORIGINZ) e.origin[2] = rdCoord(r);
    bool pred = bits & UF_PREDINFO;
    if (bits & UF_ANGLESXZ) {
        e.angles[0] = pred ? r.angle16() : r.angle();
        e.angles[2] = pred ? r.angle16() : r.angle();
    }
    if (bits & UF_ANGLESY) e.angles[1] = pred ? r.angle16() : r.angle();
    if ((bits & (UF_EFFECTS | UF_EFFECTS2_OLD)) == (UF_EFFECTS | UF_EFFECTS2_OLD)) e.effects = static_cast<uint32_t>(r.s32());
    else if (bits & UF_EFFECTS2_OLD) e.effects = r.u16();
    else if (bits & UF_EFFECTS) e.effects = r.u8();
    for (int i = 0; i < 3; ++i) e.move[i] = e.velocity[i] = 0;
    e.msec = 0;
    if (pred) {
        unsigned p = r.u8();
        for (int i = 0; i < 3; ++i)
            if (p & (1u << i)) e.move[i] = r.s16();
        if (p & 8) e.pmovetype = r.u8();
        if (p & 16) { e.velocity[0] = r.s16(); e.velocity[1] = r.s16(); }
        if (p & 32) e.velocity[2] = r.s16();
        if (p & 64) e.msec = r.u8();
        if (p & 128) {                            // 7 or 15 bits
            e.weaponframe = r.u8();
            if (e.weaponframe & 128) e.weaponframe = (e.weaponframe & 127) | r.u8() << 7;
        }
    }
    for (int i = 0; i < 3; ++i)
        if (bits & (i == 1 ? UF_ANGLESY : UF_ANGLESXZ))
            e.view[i] = std::remainder(e.angles[i] * (i ? 1.0f : pred ? -3.0f : -1.0f), 360.0f);
    if (bits & UF_MODEL) e.modelindex = wide ? r.u16() : r.u8();
    if (bits & UF_SKIN) e.skinnum = wide ? r.s16() : r.u8();
    if (bits & UF_COLORMAP) e.colormap = r.u8();
    if (bits & UF_SOLID) e.solid = r.u16() != 0;
    if (bits & UF_FLAGS) r.u8();
    if (bits & UF_ALPHA) e.alpha = r.u8();
    if (bits & UF_SCALE) r.u8();
    if (bits & UF_DRAWFLAGS)
        if ((r.u8() & 7) >= 6) r.u8();            // abslight with MLS_ADDLIGHT and above
    if (bits & UF_TAGINFO) {
        if (readEntityRef(r) >= kRdMaxEdicts) throw ProtocolError("RD: bad tag entity");
        r.u8();
    }
    if (bits & UF_LIGHT) r.skip(10);
    if (bits & UF_TRAILEFFECT)
        if (r.u16() & 0x8000) r.u16();            // emit effect
    if (bits & UF_COLORMOD) r.skip(3);
    if (bits & UF_GLOW) r.skip(5);
    if (bits & UF_FATNESS) r.u8();
    if (bits & UF_MODELINDEX2) e.modelindex2 = wide ? r.u16() : r.u8();
    if (bits & UF_GRAVITYDIR) r.skip(2);
    if (e.modelindex >= 4096 || e.modelindex2 >= 4096) throw ProtocolError("RD: model index out of range");
    for (float v : e.origin)
        if (!std::isfinite(v)) throw ProtocolError("RD: non-finite origin");
    out = e;
}

void SvcParser::parseRdEntities(MsgReader& r, int incomingSequence) {
    // Mirrors ezQuake CL_RD_ParseEntities: build the next frame aside, publish only when complete.
    float time = r.f32();
    if (!std::isfinite(time)) throw ProtocolError("RD: bad frame time");
    if (rdEntities.empty()) rdEntities.resize(kMaxClients + 1);  // grows to the highest number seen, not to the 32k possible ones
    if (rdBaselines.empty()) rdBaselines.resize(kRdMaxEdicts);
    std::vector<RdEntity> next = rdEntities;
    bool valid = rdValid;
    int last = 0;
    for (;;) {
        unsigned word = r.u16();
        if (!word) break;
        bool remove = word & 0x8000;
        unsigned number = word & 0x3fff;
        if (word & 0x4000) number |= unsigned(r.u8()) << 14;
        if (number >= kRdMaxEdicts) throw ProtocolError("RD: entity number out of range");
        if (!number && remove && !last) {  // reset-world marker
            std::fill(next.begin(), next.end(), RdEntity{});
            valid = true;
            ++rdResets;
            continue;
        }
        if (!number || static_cast<int>(number) <= last) throw ProtocolError("RD: entity numbers not ascending");
        last = static_cast<int>(number);
        if (number >= next.size()) {
            if (remove) continue;
            next.resize(number + 1);
        }
        if (remove) {
            next[number] = RdEntity{};
            continue;
        }
        const RdEntity* old = next[number].number ? &next[number] : nullptr;
        const RdEntity* base = rdBaselines[number].number ? &rdBaselines[number] : nullptr;
        RdEntity e;
        parseRdState(r, e, old, base, static_cast<int>(number));
        next[number] = e;
    }
    if (!valid) return;  // wait for the reset-world marker
    rdEntities = std::move(next);
    rdValid = true;
    rdTime = time;
    validSequence = incomingSequence;
    for (int i = 0; i < kMaxClients; ++i) {  // CL_RD_ToPlayer
        const RdEntity& e = rdEntities[static_cast<size_t>(i) + 1];
        PlayerState& st = playerStates[i];
        if (!e.number) {
            if (st.sequence != lastSequence) st.sequence = 0;  // not in this frame, unless a svc_playerinfo just brought him
            continue;
        }
        st = PlayerState{};
        st.sequence = lastSequence;
        const int type = e.pmovetype & 63;  // MOVETYPE_*: 0 none, 5 fly, 6 toss, 8 noclip, 10 bounce, 15 lock
        const int pmc = type == 0 ? 5 : type == 5 ? 4 : type == 8 ? 3 : type == 15 ? 6 : e.pmovetype & 64 ? 1 : 0;
        st.flags = pmc << kPfPmcShift | (e.pmovetype & 128 ? kPfOnGround : 0) | (e.solid ? kPfSolid : 0) |
                   (type == 6 || type == 10 ? kPfDead : 0);
        st.frame = e.frame;
        st.msec = e.msec;
        st.modelindex = e.modelindex;
        st.skinnum = e.skinnum;
        st.effects = static_cast<int>(e.effects);
        st.weaponframe = e.weaponframe;
        st.alpha = e.alpha;
        for (int k = 0; k < 3; ++k) {
            st.origin[k] = e.origin[k];
            st.velocity[k] = e.velocity[k] / 8.0f;
            st.viewangles[k] = e.view[k];
            st.move[k] = e.move[k];
        }
    }
}

void SvcParser::readVwep(const std::string& line) {
    std::istringstream in(line.substr(7));
    std::vector<std::string> names;
    for (std::string n; names.size() < 32 && in >> n;) {  // MAX_VWEP_MODELS
        if (n.find("..") != std::string::npos || n[0] == '/' || n.find_first_of("\\:") != std::string::npos) return;
        if (n != "-") {
            if (n.find('/') == std::string::npos) n = "progs/" + n;
            if (n.find('.') == std::string::npos) n += ".mdl";
        }
        names.push_back(std::move(n));
    }
    vwep = std::move(names);
}

bool SvcParser::readTeamInfo(const std::string& line) {
    TeamInfo t;
    int slot = -1, used = 0;
    if (std::sscanf(line.c_str(), "//tinfo %d %f %f %f %d %d %d \"%n", &slot, &t.at[0], &t.at[1], &t.at[2], &t.health, &t.armor, &t.items, &used) != 7 || !used || slot < 0 || slot >= kMaxClients) return false;
    const size_t end = line.find('"', static_cast<size_t>(used));
    if (end == std::string::npos) return false;
    t.nick = plainName(line.substr(static_cast<size_t>(used), std::min<size_t>(end - static_cast<size_t>(used), 32)));
    std::sscanf(line.c_str() + end + 1, "%d %d %d %d", &t.counts[0], &t.counts[1], &t.counts[2], &t.counts[3]);  // older servers send none
    t.when = now;
    teamInfo[static_cast<size_t>(slot)] = std::move(t);
    return true;
}

bool SvcParser::readWeaponStats(const std::string& line) {
    static const char* const kNames[] = {"axe", "sg", "ssg", "ng", "sng", "gl", "rl", "lg"};
    int slot = -1;
    char weapon[8] = "";
    WeaponStat w;
    if (std::sscanf(line.c_str(), "//wps %d %7s %d %d", &slot, weapon, &w.attacks, &w.hits) != 4 || slot < 0 || slot >= kMaxClients) return false;
    for (size_t k = 0; k < std::size(kNames); k++)
        if (std::string(weapon) == kNames[k]) return weaponStats[static_cast<size_t>(slot)][k] = w, true;
    return false;
}

bool SvcParser::readQtvUser(const std::string& line) {
    int action = 0, id = 0, used = 0;  // 1 joined, 2 another name, 3 left, 4 was here already
    if (std::sscanf(line.c_str(), "//qul %d %d %n", &action, &id, &used) != 2 || action < 1 || action > 4) return false;
    if (action == 3) return qtvUsers.erase(id) > 0;
    std::string name = used ? line.substr(static_cast<size_t>(used), 64) : "";
    if (!name.empty() && name.front() == '"') name = name.substr(1, name.find('"', 1) - 1);
    while (!name.empty() && (name.back() == '\n' || name.back() == '\r')) name.pop_back();
    if (name.empty() || (qtvUsers.size() >= 256 && !qtvUsers.contains(id))) return false;
    qtvUsers[id] = plainName(name);
    return true;
}

bool SvcParser::readSpectatorInfo(const std::string& line) {
    int spectator = -1, player = -1;
    if (std::sscanf(line.c_str(), "//spi %d %d", &spectator, &player) != 2 || spectator < 0 || spectator >= kMaxClients) return false;
    following[static_cast<size_t>(spectator)] = player >= 0 && player < kMaxClients ? player : -1;
    return true;
}

void SvcParser::addDamageDone(const DamageDone& d) {
    if (d.damage <= 0) return;
    damageDone.push_back(d);
    damageDone.back().when = now;
    if (damageDone.size() > kMaxDamageDone) damageDone.pop_front();
    ++damageDoneCount;
}

bool SvcParser::readDamageDone(const std::string& line) {
    DamageDone d;
    int how = 0, splash = 0, team = 0;
    if (std::sscanf(line.c_str(), "//ktx di %f %f %f %d %d %d %d", &d.at[0], &d.at[1], &d.at[2], &how, &d.damage, &splash, &team) != 7) return false;
    d.splash = splash != 0;
    d.team = team != 0;
    addDamageDone(d);
    return true;
}

void SvcParser::readHidden(const uint8_t* data, size_t len) {  // CL_ParseHiddenDataMessage: size, type, payload, again and again
    const auto u16 = [&](size_t at) { return data[at] | data[at + 1] << 8; };
    for (size_t at = 0; at + 6 <= len;) {
        uint32_t size;
        std::memcpy(&size, data + at, 4);
        const int type = u16(at + 4);
        at += 6;
        if (size > len - at) return;  // also -1, the end
        if (type == 7 && size == 8) {  // mvdhidden_dmgdone
            const int by = u16(at + 2), to = u16(at + 4);
            if (by >= 1 && by == watched_ + 1 && to != by && to >= 1 && to <= kMaxClients) {
                DamageDone d;
                const auto slot = static_cast<size_t>(to - 1);
                std::copy_n(playerStates[slot].origin, 3, d.at);
                d.damage = static_cast<int16_t>(u16(at + 6));
                d.splash = u16(at) & 0x8000;
                const auto tp = serverinfo.find("teamplay");
                const std::string ours = infoStr(players[static_cast<size_t>(watched_)].userinfo, "team");
                d.team = tp != serverinfo.end() && std::atoi(tp->second.c_str()) && !ours.empty() && ours == infoStr(players[slot].userinfo, "team");
                addDamageDone(d);
            }
        }
        at += size;
    }
}

void SvcParser::setServerinfo(std::string info) {
    if (info.size() >= 2 && info.front() == '"' && info.back() == '"') info = info.substr(1, info.size() - 2);
    serverinfo.clear();
    size_t p = 0;
    while (p < info.size() && info[p] == '\\') {
        const size_t k = info.find('\\', p + 1);
        if (k == std::string::npos) break;
        const size_t v = info.find('\\', k + 1);
        serverinfo[info.substr(p + 1, k - p - 1)] = info.substr(k + 1, v == std::string::npos ? std::string::npos : v - k - 1);
        p = v == std::string::npos ? info.size() : v;
    }
}

int SvcParser::rdLive() const {
    int n = 0;
    for (auto& e : rdEntities) n += e.number != 0;
    return n;
}

void SvcParser::parseSound(MsgReader& r) {  // CL_ParseStartSoundPacket
    int channel = r.u16();
    SoundEvent e;
    if (channel & SND_VOLUME) e.volume = r.u8() / 255.0f;
    if (channel & SND_ATTENUATION) e.attenuation = r.u8() / 64.0f;
    e.sound = r.u8();
    for (float& v : e.pos) v = r.coord();
    e.entity = (channel >> 3) & 1023;
    e.channel = channel & 7;
    addSoundEvent(e);
}

}  // namespace qw

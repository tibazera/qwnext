// Decoders follow ezQuake's cl_parse.c / cl_ents.c / cl_tent.c field by field.
#include "proto/svc.h"

#include <string>

namespace qw {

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
              PF_EFFECTS = 1 << 7, PF_WEAPONFRAME = 1 << 8, PF_EXTRA_PFS = 1 << 15, PF_TRANS_Z = 1 << 17;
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

void skipDeltaUsercmd(MsgReader& r) {
    int bits = r.u8();
    if (bits & CM_ANGLE1) r.s16();
    if (bits & CM_ANGLE2) r.s16();
    if (bits & CM_ANGLE3) r.s16();
    if (bits & CM_FORWARD) r.s16();
    if (bits & CM_SIDE) r.s16();
    if (bits & CM_UP) r.s16();
    if (bits & CM_BUTTONS) r.u8();
    if (bits & CM_IMPULSE) r.u8();
    r.u8();  // msec, always sent in protocol 28
}

}  // namespace

void SvcParser::setCoordSizes(MsgReader& r) const {
    bool fc = ext.fte & kFteFloatCoords;
    r.coordSize = fc ? 4 : 2;
    r.angleSize = fc ? 2 : 1;
}

void SvcParser::parse(MsgReader& r, int incomingSequence, int outgoingSequence) {
    setCoordSizes(r);
    dropRanges.clear();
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
                if (ev_.print) ev_.print(level, s);
                break;
            }
            case svc_centerprint: r.str(); break;
            case svc_stufftext: {
                std::string s = r.str();
                if (s.rfind("packet ", 0) == 0) dropRanges.emplace_back(cmdStart, r.pos());
                if (ev_.stufftext) ev_.stufftext(s);
                break;
            }
            case svc_damage: r.u8(); r.u8(); skipCoords(r, 3); break;
            case svc_serverdata: parseServerData(r); setCoordSizes(r); break;
            case svc_setangle: for (int i = 0; i < 3; ++i) r.angle(); break;
            case svc_lightstyle: r.u8(); r.str(); break;
            case svc_sound: parseSound(r); break;
            case svc_stopsound: r.s16(); break;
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
                if (r.u8() >= kMaxClients) throw ProtocolError("svc_updateentertime > MAX_CLIENTS");
                r.f32();
                break;
            }
            case svc_spawnbaseline: {
                int i = r.s16();
                if (i < 0 || i >= kMaxEdicts) throw ProtocolError("svc_spawnbaseline: bad entity number");
                parseBaseline(r, baselines[i]);
                break;
            }
            case svc_fte_spawnbaseline2: {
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
                ++staticEntities;
                break;
            }
            case svc_fte_spawnstatic2: {
                if (!(ext.fte & kFteSpawnStatic2)) throw ProtocolError("spawnstatic2 without SPAWNSTATIC2");
                EntityState es;
                parseDelta(r, EntityState{}, es, r.u16());
                ++staticEntities;
                break;
            }
            case svc_temp_entity: parseTempEntity(r); break;
            case svc_killedmonster:
            case svc_foundsecret:
            case svc_smallkick:
            case svc_bigkick:
            case svc_sellscreen: break;
            case svc_updatestat: {
                int i = r.u8();
                int v = r.u8();
                if (i < static_cast<int>(stats.size())) stats[i] = v;
                break;
            }
            case svc_updatestatlong: {
                int i = r.u8();
                int v = r.s32();
                if (i < static_cast<int>(stats.size())) stats[i] = v;
                break;
            }
            case svc_spawnstaticsound: skipCoords(r, 3); r.u8(); r.u8(); r.u8(); break;
            case svc_cdtrack: r.u8(); break;
            case svc_intermission: skipCoords(r, 3); for (int i = 0; i < 3; ++i) r.angle(); break;
            case svc_finale: r.str(); break;
            case svc_muzzleflash: r.s16(); break;
            case svc_updateuserinfo: {
                int slot = r.u8();
                if (slot >= kMaxClients) throw ProtocolError("svc_updateuserinfo > MAX_CLIENTS");
                players[slot].userid = r.s32();
                players[slot].userinfo = r.str();
                break;
            }
            case svc_setinfo: {
                int slot = r.u8();
                if (slot >= kMaxClients) throw ProtocolError("svc_setinfo > MAX_CLIENTS");
                r.str();
                r.str();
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
            case svc_chokecount: r.u8(); break;
            case svc_modellist: parseList(r, true, false); break;
            case svc_fte_modellistshort:
                if (!(ext.fte & kFteModelDbl)) throw ProtocolError("modellistshort without MODELDBL");
                parseList(r, true, true);
                break;
            case svc_soundlist: parseList(r, false, false); break;
            case svc_packetentities: parsePacketEntities(r, false, incomingSequence, outgoingSequence); break;
            case svc_deltapacketentities: parsePacketEntities(r, true, incomingSequence, outgoingSequence); break;
            case svc_maxspeed: r.f32(); break;
            case svc_entgravity: r.f32(); break;
            case svc_setpause: r.u8(); break;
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
    playernum = r.u8();
    spectator = playernum & 128;
    playernum &= 127;
    if (playernum >= kMaxClients) throw ProtocolError("svc_serverdata: bad playernum");
    levelname = r.str();
    for (int i = 0; i < 10; ++i) r.f32();  // movevars
    models.assign(1, "");
    sounds.assign(1, "");
    for (auto& b : baselines) b = EntityState{};
    players = {};
    playerStates = {};
    playerModel = 0;
    stats = {};
    serverinfo.clear();
    for (auto& f : frames) f = Frame{};
    validSequence = 0;
    staticEntities = 0;
    if (ev_.serverdata) ev_.serverdata();
}

void SvcParser::parseList(MsgReader& r, bool isModels, bool shortCount) {
    auto& list = isModels ? models : sounds;
    size_t n = shortCount ? r.u16() : r.u8();
    for (;;) {
        std::string s = r.str();
        if (s.empty()) break;
        ++n;
        if (n >= 4096) throw ProtocolError("model/sound list too long");
        if (n >= 256 && !(isModels && (ext.fte & kFteModelDbl))) throw ProtocolError("list exceeds 255 without MODELDBL");
        if (list.size() <= n) list.resize(n + 1);
        list[n] = s;
        if (isModels && s == "progs/player.mdl") playerModel = static_cast<int>(n);
    }
    int next = r.u8();
    if (next && isModels) next = static_cast<int>((n & 0xff00) + static_cast<size_t>(next));
    if (isModels) {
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
    const size_t maxEntities = (ext.fte & kFte256PacketEntities) ? 256 : 64;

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
    st = PlayerState{};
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
    if (flags & PF_COMMAND) skipDeltaUsercmd(r);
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

void SvcParser::parseTempEntity(MsgReader& r) {
    int type = r.u8();
    switch (type) {
        case TE_LIGHTNING1:
        case TE_LIGHTNING2:
        case TE_LIGHTNING3: r.s16(); skipCoords(r, 6); return;
        case TE_GUNSHOT:
        case TE_BLOOD: r.u8(); skipCoords(r, 3); return;
        case TE_LIGHTNINGBLOOD: skipCoords(r, 3); return;
        default:
            if (type > TE_LIGHTNINGBLOOD) throw ProtocolError("unknown temp entity " + std::to_string(type));
            skipCoords(r, 3);
    }
}

void SvcParser::parseSound(MsgReader& r) {
    int channel = r.u16();
    if (channel & SND_VOLUME) r.u8();
    if (channel & SND_ATTENUATION) r.u8();
    r.u8();  // sound number
    skipCoords(r, 3);
}

}  // namespace qw

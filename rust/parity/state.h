// The whole state of an SvcParser as text, for the comparisons with the Rust one: examples/common/state.rs prints the same.
#pragma once
#include <algorithm>
#include <cstdio>
#include <cstdlib>
#include <fstream>
#include <iterator>
#include <memory>

#include "client/scene.h"
#include "proto/checksum.h"
#include "proto/qwchar.h"
#include "proto/svc.h"
using namespace qw;

namespace qw {
std::string infoStr(const std::string& info, const std::string& key) {  // as client/scene.cpp, which needs the whole client
    const std::string k = "\\" + key + "\\";
    for (size_t at = 0; (at = info.find(k, at)) != std::string::npos; at += 1)
        if (std::count(info.begin(), info.begin() + static_cast<std::ptrdiff_t>(at), '\\') % 2 == 0) {
            const size_t v = at + k.size();
            return info.substr(v, info.find('\\', v) - v);
        }
    return {};
}
}  // namespace qw

static std::string out;
static void n(long long v) { out += std::to_string(v) + ' '; }
static void f(float v) { uint32_t b; std::memcpy(&b, &v, 4); n(b); }
static void d(double v) { uint64_t b; std::memcpy(&b, &v, 8); out += std::to_string(b) + ' '; }
static void fs(const float* v, int k = 3) { while (k--) f(*v++); }
static void s(const std::string& v) { n(static_cast<long long>(v.size())); for (unsigned char c : v) { char h[3]; std::snprintf(h, 3, "%02x", c); out += h; } out += ' '; }
static void name(const char* v) { out += '\n'; out += v; out += ' '; }

static void entity(const EntityState& e) {
    n(e.number); n(e.flags); n(e.modelindex); n(e.frame); n(e.colormap); n(e.skinnum); n(e.effects); fs(e.origin); fs(e.angles); n(e.trans);
    for (int c : e.colourmod) n(c);
}
static void rdEntity(const RdEntity& e) {
    n(e.number); fs(e.origin); fs(e.angles); n(e.modelindex); n(e.modelindex2); n(e.frame); n(e.skinnum); n(e.colormap); n(e.effects); n(e.pmovetype);
    for (int k = 0; k < 3; k++) n(e.move[k]), n(e.velocity[k]);
    fs(e.view); n(e.msec); n(e.weaponframe); n(e.alpha); n(e.solid);
}

static void state(const SvcParser& p) {
    name("ext"); n(p.ext.fte); n(p.ext.fte2); n(p.ext.mvd1); n(p.zext());
    name("server"); n(p.servercount); n(p.playernum); n(p.spectator); s(p.gamedir); s(p.levelname); fs(p.movevars.data(), 10);
    name("models"); for (auto& v : p.models) s(v); n(p.playerModel);
    name("sounds"); for (auto& v : p.sounds) s(v);
    name("vwep"); for (auto& v : p.vwep) s(v);
    name("info"); for (auto& [k, v] : p.serverinfo) s(k), s(v);
    name("styles"); for (auto& v : p.lightstyles) s(v);
    for (int i = 0; i < kMaxClients; i++) {
        const auto& q = p.players[i];
        name("player"); n(i); n(q.userid); n(q.frags); n(q.ping); n(q.pl); d(q.entered); s(q.userinfo); s(infoStr(q.userinfo, "team"));
        const auto& t = p.playerStates[i];
        n(t.flags); n(t.frame); n(t.msec); n(t.modelindex); n(t.skinnum); n(t.effects); n(t.weaponframe); n(t.alpha);
        fs(t.origin); fs(t.velocity); fs(t.viewangles); for (int v : t.move) n(v); n(t.weapon); n(t.sequence);
        for (int v : p.playerStats[i]) n(v);
        const auto& m = p.teamInfo[i];
        d(m.when); fs(m.at); n(m.health); n(m.armor); n(m.items); for (int v : m.counts) n(v); s(m.nick);
        for (auto& w : p.weaponStats[i]) n(w.attacks), n(w.hits);
        n(p.following[i]); d(p.muzzleFlash[i]);
    }
    name("stats"); for (int v : p.stats) n(v); fs(p.statNumbers.data(), 256); for (auto& [k, v] : p.statTexts) n(k), s(v);
    name("qtv"); for (auto& [k, v] : p.qtvUsers) n(k), s(v);
    name("center"); s(p.centerprint); n(p.centerprintCount);
    name("damage"); n(p.damageArmor); n(p.damageBlood); fs(p.damageFrom); n(p.damageCount); n(p.bonusCount); n(p.kickCount); n(p.kickBig); n(p.choked);
    for (auto& v : p.damageDone) fs(v.at), n(v.damage), n(v.splash), n(v.team), d(v.when);
    n(p.damageDoneCount);
    name("view"); fs(p.setAngles); n(p.turnKind); n(p.setAngleCount); n(p.paused); n(p.intermission); fs(p.intermissionOrigin); fs(p.intermissionAngles);
    name("beams"); for (auto& b : p.beams) n(b.entity), n(b.type), fs(b.start), fs(b.end), d(b.endTime);
    name("explosions"); for (auto& e : p.explosions) if (d(e.start); e.start != -1) fs(e.pos);
    name("temps"); for (auto& e : p.tempEvents) n(e.type), n(e.count), fs(e.pos), d(e.time); n(p.tempEventCount);
    name("heard"); for (auto& e : p.soundEvents) n(e.entity), n(e.channel), n(e.sound), f(e.volume), f(e.attenuation), fs(e.pos), s(e.local ? e.local : ""); n(p.soundEventCount);
    name("loops"); for (auto& e : p.staticSounds) n(e.sound), f(e.volume), f(e.attenuation), fs(e.pos);
    for (auto& v : p.frames) if (v.valid || v.sequence) { name("frame"); n(v.deltaSequence); n(v.sequence); n(v.valid); for (auto& e : v.entities) entity(e); }
    name("valid"); n(p.validSequence); n(p.entityFlushes); n(p.lastSequence);
    for (size_t i = 0; i < p.baselines.size(); i++) if (std::memcmp(&p.baselines[i], &p.baselines[2047], sizeof(EntityState))) { name("baseline"); n(static_cast<long long>(i)); entity(p.baselines[i]); }
    name("statics"); for (auto& e : p.statics) entity(e);
    for (auto& e : p.rdEntities) if (e.number) { name("rd"); rdEntity(e); }
    for (auto& e : p.rdBaselines) if (e.number) { name("rdbase"); rdEntity(e); }
    name("rdstate"); n(p.rdValid); f(p.rdTime); n(p.rdResets); n(p.rdLive());
    name("counts"); for (auto v : p.counts) n(static_cast<long long>(v));
    name("stuffs"); for (auto& v : p.stuffs) n(v.start), n(v.end), s(v.text);
    name("downloads"); for (auto& v : p.downloads) n(v.first), n(v.second);
}

static uint64_t sumOf(const std::string& text) {
    uint64_t hash = 0xcbf29ce484222325;
    for (unsigned char b : text) hash = (hash ^ b) * 0x100000001b3;
    return hash;
}

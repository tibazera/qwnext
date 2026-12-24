#include "client/scene.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <cstdlib>

namespace qw {

static int newestPlayerSequence(const SvcParser& p) {
    int newest = 0;
    for (const PlayerState& s : p.playerStates) newest = std::max(newest, s.sequence);
    return newest;
}

bool playerCurrent(const SvcParser& p, int slot) {
    if (slot < 0 || slot >= kMaxClients) return false;
    const int newest = newestPlayerSequence(p);
    return newest != 0 && p.playerStates[slot].sequence == newest &&
           p.players[slot].userinfo.find("\\*spectator\\1") == std::string::npos;  // spectators have no body
}

static int infoInt(const std::string& info, const std::string& key) {
    const std::string k = "\\" + key + "\\";
    size_t at = 0;
    while ((at = info.find(k, at)) != std::string::npos) {
        // a match must start at a key: an even count of backslashes before it (key\value\key\value)
        if (std::count(info.begin(), info.begin() + static_cast<std::ptrdiff_t>(at), '\\') % 2 == 0) {
            // signed decimal prefix like atoi, saturated instead of overflowing
            const char* c = info.c_str() + at + k.size();
            while (*c == ' ' || (*c >= '\t' && *c <= '\r')) ++c;  // atoi skips leading whitespace
            const bool neg = *c == '-';
            if (*c == '-' || *c == '+') ++c;
            long long v = 0;
            while (*c >= '0' && *c <= '9' && v < 1000000) v = v * 10 + (*c++ - '0');
            return static_cast<int>(neg ? -v : v);
        }
        at += 1;
    }
    return 0;
}

std::string infoStr(const std::string& info, const std::string& key) {
    const std::string k = "\\" + key + "\\";
    for (size_t at = 0; (at = info.find(k, at)) != std::string::npos; at += 1)
        if (std::count(info.begin(), info.begin() + static_cast<std::ptrdiff_t>(at), '\\') % 2 == 0) {
            const size_t v = at + k.size();
            return info.substr(v, info.find('\\', v) - v);
        }
    return {};
}

std::string playerSkinName(const std::string& userinfo) { return safeSkinName(infoStr(userinfo, "skin")); }

std::string safeSkinName(std::string s) {
    if (s.size() > 32 || s.find("..") != std::string::npos || s == "base") return {};
    for (char c : s)
        if (!std::isalnum(static_cast<unsigned char>(c)) && c != '-' && c != '_' && c != '.') return {};
    return s;
}

void forceLooks(const SvcParser& p, int refSlot, const ForcedLooks& f, Scene& s) {
    const std::string team = refSlot >= 0 && refSlot < kMaxClients ? infoStr(p.players[refSlot].userinfo, "team") : std::string();
    for (SceneEntity& e : s.entities) {
        if (e.slot < 0) continue;
        const bool mate = e.slot == refSlot || (!team.empty() && infoStr(p.players[e.slot].userinfo, "team") == team);
        if (const int c = mate ? f.teamColors : f.enemyColors; c >= 0) e.colors = c;
        if (f.noSkins) e.skin.clear();
        if (const std::string& k = mate ? f.teamSkin : f.enemySkin; !k.empty()) e.skin = k;
    }
}

int playerColors(const std::string& userinfo) {
    const int top = std::clamp(infoInt(userinfo, "topcolor"), 0, 13), bottom = std::clamp(infoInt(userinfo, "bottomcolor"), 0, 13);
    return top << 4 | bottom;
}

void translateSkin(std::vector<uint8_t>& skin, int colors) {
    if (colors < 0) return;
    uint8_t map[256];
    for (int i = 0; i < 256; i++) map[i] = static_cast<uint8_t>(i);
    const int top = (colors >> 4) * 16, bottom = (colors & 15) * 16;
    for (int i = 0; i < 16; i++) {  // rows past 7 run the other way (they are drawn bright to dark)
        map[16 + i] = static_cast<uint8_t>(top < 128 ? top + i : top + 15 - i);
        map[96 + i] = static_cast<uint8_t>(bottom < 128 ? bottom + i : bottom + 15 - i);
    }
    for (uint8_t& c : skin) c = map[c];
}

// A player body left as a packet entity (dead body, KTX bots) points at its player by colormap 1..32.
static void bodyColors(const SvcParser& p, int modelindex, int colormap, SceneEntity& se) {
    if (!p.playerModel || modelindex != p.playerModel || colormap < 1 || colormap > kMaxClients) return;
    se.slot = colormap - 1;
    se.colors = playerColors(p.players[se.slot].userinfo);
    se.skin = playerSkinName(p.players[se.slot].userinfo);
}

namespace {
// CL_LinkPacketEntities / CL_LinkPlayers: EF_BRIGHTLIGHT 400, EF_DIMLIGHT, EF_BLUE and EF_RED (quad, pent) 200.
// ponytail: QW adds rand() & 31 to the radius each frame; left out so captures are reproducible.
void effectLight(int effects, const float* org, Scene& out) {
    if (effects & 4) out.lights.push_back({{org[0], org[1], org[2]}, 400});
    else if ((effects & 192) == 192) out.lights.push_back({{org[0], org[1], org[2]}, 200, {1.25f, 0.55f, 1.5f}});  // quad and pent
    else if (effects & 64) out.lights.push_back({{org[0], org[1], org[2]}, 200, {0.5f, 0.75f, 1.7f}});
    else if (effects & 128) out.lights.push_back({{org[0], org[1], org[2]}, 200, {1.6f, 0.5f, 0.4f}});
    else if (effects & 8) out.lights.push_back({{org[0], org[1], org[2]}, 200});
}
}  // namespace

void buildScene(const SvcParser& p, int track, Scene& out, bool trackedBody) {
    out = Scene{};
    if (p.models.size() >= 2) out.map = p.models[1];
    auto modelName = [&](int idx) { return idx > 0 && static_cast<size_t>(idx) < p.models.size() ? p.models[idx] : std::string(); };

    if (!playerCurrent(p, track)) {
        track = -1;
        for (int i = 0; i < kMaxClients && track < 0; i++)
            if (playerCurrent(p, i)) track = i;
    }
    out.tracked = track;
    if (track >= 0) {
        const PlayerState& s = p.playerStates[track];
        for (int k = 0; k < 3; k++) { out.eye[k] = s.origin[k]; out.angles[k] = s.viewangles[k]; }
        out.eye[2] += 22;  // DEFAULT_VIEWHEIGHT
    }
    if (p.validSequence)
        for (const EntityState& e : p.frames[p.validSequence & kUpdateMask].entities) {
            SceneEntity se{modelName(e.modelindex), e.frame, {e.origin[0], e.origin[1], e.origin[2]}, {e.angles[0], e.angles[1], e.angles[2]}};
            se.number = e.number;
            bodyColors(p, e.modelindex, e.colormap, se);
            if (!se.model.empty()) out.entities.push_back(se);
            effectLight(e.effects, e.origin, out);
        }
    if (p.rdValid)  // FTE replacement deltas keep their own entity table (M2-D5)
        for (const RdEntity& e : p.rdEntities) {
            if (!e.number || e.number <= kMaxClients) continue;  // players come from playerinfo
            SceneEntity se{modelName(e.modelindex), e.frame, {e.origin[0], e.origin[1], e.origin[2]}, {e.angles[0], e.angles[1], e.angles[2]}};
            se.number = e.number;
            bodyColors(p, e.modelindex, e.colormap, se);
            if (!se.model.empty()) out.entities.push_back(se);
            effectLight(static_cast<int>(e.effects), e.origin, out);
        }
    for (int j = 0; j < kMaxClients; j++) {  // every current player glows, the followed one too
        if (!playerCurrent(p, j)) continue;
        const PlayerState& o = p.playerStates[j];
        effectLight(o.effects, o.origin, out);
        if (p.muzzleFlash[j] >= 0 && p.now >= p.muzzleFlash[j] && p.now - p.muzzleFlash[j] < 0.1) {  // CL_MuzzleFlash
            const float yaw = o.viewangles[1] / 57.29578f, pitch = o.viewangles[0] / 57.29578f;
            const float fwd[3] = {std::cos(pitch) * std::cos(yaw), std::cos(pitch) * std::sin(yaw), -std::sin(pitch)};
            out.lights.push_back({{o.origin[0] + 18 * fwd[0], o.origin[1] + 18 * fwd[1], o.origin[2] + 16 + 18 * fwd[2]}, 200, {1.25f, 0.98f, 0.65f}});
        }
    }
    for (const SvcParser::Explosion& x : p.explosions) {  // CL_UpdateExplosions: frame = 10 * age; past the last frame Assets skips it
        if (x.start < 0 || p.now < x.start || p.now - x.start >= 1) continue;
        if (p.now - x.start < 0.5)  // CL_ParseTEnt: radius 350, decay 300 per second, gone after 0.5 s
            out.lights.push_back({{x.pos[0], x.pos[1], x.pos[2]}, static_cast<float>(350 - 300 * (p.now - x.start)), {1.35f, 0.88f, 0.48f}});
        out.entities.push_back({"progs/s_explod.spr", static_cast<int>((p.now - x.start) * 10), {x.pos[0], x.pos[1], x.pos[2]}, {0, 0, 0}});
    }
    for (size_t bi = 0; bi < p.beams.size(); bi++) {  // CL_UpdateBeams: 30-unit bolt segments from start to end
        const Beam& b = p.beams[bi];
        if (b.endTime < p.now || b.type < 1 || b.type > 3) continue;
        float start[3] = {b.start[0], b.start[1], b.start[2]};
        if (b.entity >= 1 && b.entity <= kMaxClients && b.entity - 1 == track)  // the followed player shoots from the eye
            for (int k = 0; k < 3; k++) start[k] = out.eye[k] - (k == 2 ? 22 : 0);
        out.lights.push_back({{b.end[0], b.end[1], b.end[2]}, 180, {0.6f, 0.85f, 1.6f}, true});
        float dist[3] = {b.end[0] - start[0], b.end[1] - start[1], b.end[2] - start[2]};
        float yaw = 0, pitch = 0;
        if (dist[0] == 0 && dist[1] == 0) pitch = dist[2] > 0 ? 90 : 270;
        else {
            yaw = std::atan2(dist[1], dist[0]) * 57.29578f;
            if (yaw < 0) yaw += 360;
            pitch = std::atan2(dist[2], std::sqrt(dist[0] * dist[0] + dist[1] * dist[1])) * 57.29578f;
            if (pitch < 0) pitch += 360;
        }
        float d = std::sqrt(dist[0] * dist[0] + dist[1] * dist[1] + dist[2] * dist[2]);
        if (d <= 0) continue;
        for (float& v : dist) v /= d;
        const std::string model = b.type == 1 ? "progs/bolt.mdl" : b.type == 2 ? "progs/bolt2.mdl" : "progs/bolt3.mdl";
        float org[3] = {start[0], start[1], start[2]};
        for (int seg = 0; d > 0 && seg < 128; seg++, d -= 30) {  // ponytail: 128 segments (3840 units) cap
            // QW rolls each segment at random every frame; a fixed spread per segment keeps captures reproducible
            out.entities.push_back({model, 0, {org[0], org[1], org[2]}, {pitch, yaw, static_cast<float>((seg * 137 + bi * 59) % 360)}});
            for (int k = 0; k < 3; k++) org[k] += dist[k] * 30;
        }
    }
    for (int j = 0; j < kMaxClients; j++) {
        if ((j == track && !trackedBody) || !playerCurrent(p, j)) continue;
        const PlayerState& o = p.playerStates[j];
        // CL_LinkPlayers: the body pitches a third of the view pitch, the other way.
        SceneEntity se{modelName(o.modelindex), o.frame, {o.origin[0], o.origin[1], o.origin[2]}, {-o.viewangles[0] / 3, o.viewangles[1], 0}};
        if (o.modelindex == p.playerModel && p.playerModel) {  // a PF_MODEL replacement keeps its own skin, like GLQW
            se.slot = j;
            se.colors = playerColors(p.players[j].userinfo);
            se.skin = playerSkinName(p.players[j].userinfo);
        }
        if (!se.model.empty()) out.entities.push_back(se);
    }
}

}  // namespace qw

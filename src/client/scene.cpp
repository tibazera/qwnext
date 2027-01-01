#include "client/scene.h"

#include "proto/qwchar.h"

#include "client/motion.h"

#include <algorithm>
#include <cctype>
#include <cmath>
#include <string_view>
#include <cstdlib>
#include <optional>
#include <random>

namespace qw {

int newestPlayerSequence(const SvcParser& p) {
    int newest = 0;
    for (const PlayerState& s : p.playerStates) newest = std::max(newest, s.sequence);
    return newest;
}

bool playerPresent(const SvcParser& p, int slot) {
    if (slot < 0 || slot >= kMaxClients) return false;
    const std::string& info = p.players[slot].userinfo;
    return info.find("\\name\\") != std::string::npos && info.find("\\*spectator\\1") == std::string::npos;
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
            const std::string value = info.substr(v, info.find('\\', v) - v);
            return key == "name" ? plainName(value) : value;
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

ForcedLooks allowedLooks(ForcedLooks f, int fpd) {
    if (fpd & (256 | 512)) f.enemyByPlayer = 0;
    if (fpd & 256) f.teamSkin.clear(), f.enemySkin.clear(), f.teamPower = {}, f.enemyPower = {};
    if (fpd & 512) f.teamColors = f.enemyColors = -1;
    if (fpd & (256 | 512)) f.teamTint = f.enemyTint = -1;
    return f;
}

// Skin_AsNameOrId of ezQuake. Empty: this player keeps the skin they chose.
static std::string skinOfPlayer(const SvcParser& p, int slot, int kind, bool mate, const std::string& team) {
    if (kind == 1) {
        std::string name = qwReadable(infoStr(p.players[slot].userinfo, "name"));
        for (char& c : name) c = std::isalnum(static_cast<unsigned char>(c)) || c == '-' || c == '.' ? static_cast<char>(std::tolower(static_cast<unsigned char>(c))) : '_';
        return safeSkinName(name);
    }
    if (kind == 2) return std::to_string(p.players[slot].userid);
    if (kind != 3) return {};
    int n = 0;  // TP_PlayersNumber: their place among the players of that side
    for (int i = 0; i <= slot; i++)
        if (playerPresent(p, i) || i == slot) n += (!team.empty() && infoStr(p.players[i].userinfo, "team") == team) == mate;
    return (mate ? "t" : "e") + std::to_string(n);
}

void forceLooks(const SvcParser& p, int refSlot, const ForcedLooks& f, Scene& s) {
    const std::string team = refSlot >= 0 && refSlot < kMaxClients ? infoStr(p.players[refSlot].userinfo, "team") : std::string();
    for (SceneEntity& e : s.entities) {
        if (e.slot < 0 || e.art != kArtDefault) continue;  // the pieces of the museum show their own look
        const bool mate = e.slot == refSlot || (!team.empty() && infoStr(p.players[e.slot].userinfo, "team") == team);
        if (const int c = mate ? f.teamColors : f.enemyColors; c >= 0) e.colors = c;
        if (f.noSkins) e.skin.clear();
        if (const std::string k = skinOfPlayer(p, e.slot, mate ? f.teamByPlayer : f.enemyByPlayer, mate && !team.empty(), team); !k.empty()) e.skin = k;
        if (const std::string& k = mate ? f.teamSkin : f.enemySkin; !k.empty()) e.skin = k;
        if (isBody(e.model)) {  // the frames of the deaths and of the bodies: 41 to 102
            const bool dead = e.frame >= 41 && e.frame <= 102;
            e.tint = mate ? f.teamTint : f.enemyTint;
            e.tintMode = dead && f.tintModeDead >= 0 ? f.tintModeDead : f.tintMode;
        }
        const int power = (e.effects & 64 ? 1 : 0) + (e.effects & 128 ? 2 : 0);
        if (const auto& all = mate ? f.teamPower : f.enemyPower; power && !all[power - 1].empty()) e.skin = all[power - 1];
    }
}

void outlineModels(const SvcParser& p, int refSlot, int color, int team, int enemy, bool shirts, Scene& s) {
    std::array<int, kMaxClients> shirt;
    shirt.fill(-1);
    if (shirts)
        for (const SceneEntity& e : s.entities)
            if (e.slot >= 0 && e.slot < kMaxClients && e.colors >= 0) shirt[static_cast<size_t>(e.slot)] = static_cast<int>(kPlayerColors[std::min(topOf(e.colors), kLastColor)].rgb);
    const std::string mine = refSlot >= 0 && refSlot < kMaxClients ? infoStr(p.players[refSlot].userinfo, "team") : std::string();
    for (SceneEntity& e : s.entities) {
        if (!e.model.ends_with(".mdl") && !e.model.ends_with(".bsp")) continue;
        if (e.model == "progs/eyes.mdl" || e.model.rfind("progs/flame", 0) == 0 || e.model.rfind("progs/bolt", 0) == 0) continue;
        const int slot = e.slot >= 0 ? e.slot : e.holder;
        const bool mate = slot >= 0 && slot < kMaxClients && (slot == refSlot || (!mine.empty() && infoStr(p.players[slot].userinfo, "team") == mine));
        const int worn = slot >= 0 && slot < kMaxClients ? shirt[static_cast<size_t>(slot)] : -1;
        const int own = slot < 0 ? -1 : worn >= 0 ? worn : mate ? team : enemy;
        e.outline = own >= 0 ? own : color;
    }
}

std::vector<std::array<float, 4>> shadowsOf(const Scene& s, int which, const float eye[3]) {
    std::vector<std::array<float, 4>> out;
    if (which <= 0) return out;
    static constexpr const char* kItems[] = {"progs/g_", "progs/armor", "progs/backpack", "progs/quaddama", "progs/invulner", "progs/invisibl", "progs/suit", "progs/w_", "progs/b_"};
    for (const SceneEntity& e : s.entities) {
        const bool body = isBody(e.model) && !e.inHand;
        if (!body && (which < 2 || e.holder >= 0 || std::none_of(std::begin(kItems), std::end(kItems), [&](const char* k) { return e.model.rfind(k, 0) == 0; }))) continue;
        out.push_back({e.origin[0], e.origin[1], e.origin[2], body ? 22.0f : 18.0f});
    }
    const auto far = [&](const std::array<float, 4>& a) { float d = 0; for (int k = 0; k < 3; k++) d += (a[static_cast<size_t>(k)] - eye[k]) * (a[static_cast<size_t>(k)] - eye[k]); return d; };
    std::sort(out.begin(), out.end(), [&](const auto& a, const auto& b) { return far(a) < far(b); });
    if (out.size() > 32) out.resize(32);
    return out;
}

void powerupShells(Scene& s) {
    std::array<int, kMaxClients> of;
    of.fill(-1);
    for (const SceneEntity& e : s.entities)
        if (e.slot >= 0 && e.slot < kMaxClients && e.effects & (64 | 128)) of[static_cast<size_t>(e.slot)] = !(e.effects & 128) ? 0x3070ff : !(e.effects & 64) ? 0xff2818 : 0xd040ff;
    for (SceneEntity& e : s.entities) {
        const int slot = e.slot >= 0 ? e.slot : e.holder;
        if (slot >= 0 && slot < kMaxClients && e.model.ends_with(".mdl") && e.model != "progs/eyes.mdl") e.shell = of[static_cast<size_t>(slot)];
    }
}

void xrayPlayers(Scene& s, const float eye[3], float reach) {
    for (SceneEntity& e : s.entities) {
        if (e.slot < 0 || !isBody(e.model) || (e.frame >= 41 && e.frame <= 102)) continue;  // the deaths
        const float d[3] = {e.origin[0] - eye[0], e.origin[1] - eye[1], e.origin[2] - eye[2]};
        if (reach > 0 && d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > reach * reach) continue;
        e.xray = e.colors >= 0 ? static_cast<int>(kPlayerColors[std::min(topOf(e.colors), kLastColor)].rgb) : 0xffffff;
    }
}

int flameKind(const SceneEntity& e) {
    if (e.number < kRdMaxEdicts) return 0;
    return e.model == "progs/flame.mdl" ? 1 : e.model == "progs/flame2.mdl" ? 2 + (e.frame == 1) : 0;
}

int playerColors(const std::string& userinfo) {
    const auto known = [&](const char* key) { const int c = std::max(infoInt(userinfo, key), 0); return c > kLastColor ? 13 : c; };
    return colorPair(known("topcolor"), known("bottomcolor"));
}

// The palette a player's skin is drawn with: its rows 1 (shirt) and 6 (trousers) are what the skins paint them with.
std::array<uint8_t, 768> playerPalette(std::array<uint8_t, 768> palette, int colors) {
    if (colors < 0) return palette;
    const std::array<uint8_t, 768> own = palette;
    for (const auto& [row, color] : {std::pair{1, topOf(colors)}, std::pair{6, bottomOf(colors)}})
        for (int i = 0; i < 16; i++) {
            const auto c = colorShade(color, i, own.data());
            std::copy(c.begin(), c.end(), palette.begin() + (row * 16 + i) * 3);
        }
    return palette;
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

// Where the bolt of a player looking along angles ends (W_FireLightning: 600 units from 16 above the origin, through
// players, up to the world), moved from the server's last word (sent) towards the aim by share. CL_UpdateBeams.
void aimBolt(const Collision& world, const Solids& solids, const float org[3], const float angles[3], float share, float end[3]) {
    const float d2r = 3.14159265f / 180, from[3] = {org[0], org[1], org[2] + 16};
    const float d[3] = {end[0] - from[0], end[1] - from[1], end[2] - from[2]};
    const float pitch = -std::atan2(d[2], std::sqrt(d[0] * d[0] + d[1] * d[1])) / d2r, yaw = std::atan2(d[1], d[0]) / d2r;
    const float a[2] = {(pitch + angleDiff(angles[0], pitch) * share) * d2r, (yaw + angleDiff(angles[1], yaw) * share) * d2r};
    const float to[3] = {from[0] + 600 * std::cos(a[0]) * std::cos(a[1]), from[1] + 600 * std::cos(a[0]) * std::sin(a[1]),
                         from[2] - 600 * std::sin(a[0])};
    const Collision::Trace t = world.traceLine(solids.ents, from, to);
    for (int k = 0; k < 3; k++) end[k] = t.endpos[k];
}
}  // namespace

bool racing(const SvcParser& p) {
    const auto mode = p.serverinfo.find("ktxmode");
    return mode != p.serverinfo.end() && mode->second == "race";
}

bool otherRacer(const SvcParser& p, int track, int entity) { return entity > 0 && entity <= 32 && entity - 1 != track && racing(p); }

void buildScene(const SvcParser& p, int track, Scene& out, const SceneOptions& opt) {
    out = Scene{};
    const Motion* m = opt.motion;
    const double now = out.now = m ? m->now() : p.now;
    auto pose = [&](int slot) {
        const PlayerState& s = p.playerStates[slot];
        return m ? m->player(slot, s) : Motion::Pose{{s.origin[0], s.origin[1], s.origin[2]}, {s.viewangles[0], s.viewangles[1], s.viewangles[2]}};
    };
    auto add = [&](SceneEntity se, const float* org, const float* ang) {
        const Motion::Pose at = m ? m->entity(se.number, org, ang) : Motion::Pose{{org[0], org[1], org[2]}, {ang[0], ang[1], ang[2]}};
        for (int k = 0; k < 3; k++) { se.origin[k] = at.origin[k]; se.angles[k] = at.angles[k]; }
        if (!se.model.empty()) out.entities.push_back(std::move(se));
        return at;
    };
    if (p.models.size() >= 2) out.map = p.models[1];
    auto modelName = [&](int idx) { return idx > 0 && static_cast<size_t>(idx) < p.models.size() ? p.models[idx] : std::string(); };

    if (track == kNobody) track = -1;
    else if (!playerCurrent(p, track)) {
        track = -1;
        for (int i = 0; i < kMaxClients && track < 0; i++)
            if (playerCurrent(p, i)) track = i;
    }
    out.tracked = track;
    if (track >= 0) {
        const Motion::Pose s = pose(track);
        for (int k = 0; k < 3; k++) { out.eye[k] = s.origin[k]; out.angles[k] = s.angles[k]; }
        out.eye[2] += 22;  // DEFAULT_VIEWHEIGHT
    }
    if (p.validSequence)
        for (const EntityState& e : p.frames[p.validSequence & kUpdateMask].entities) {
            SceneEntity se{modelName(e.modelindex), e.frame};
            se.number = e.number;
            se.skinnum = e.skinnum;
            bodyColors(p, e.modelindex, e.colormap, se);
            effectLight(e.effects, add(std::move(se), e.origin, e.angles).origin, out);
        }
    if (p.rdValid)  // FTE replacement deltas keep their own entity table (M2-D5)
        for (const RdEntity& e : p.rdEntities) {
            if (!e.number || e.number <= kMaxClients) continue;  // players come from playerStates
            SceneEntity se{modelName(e.modelindex), e.frame};
            se.number = e.number;
            se.skinnum = e.skinnum;
            bodyColors(p, e.modelindex, e.colormap, se);
            effectLight(static_cast<int>(e.effects), add(std::move(se), e.origin, e.angles).origin, out);
        }
    for (size_t i = 0; i < p.statics.size(); i++) {  // CL_ParseStatic: never move, so Motion has no part in them
        const EntityState& e = p.statics[i];
        SceneEntity se{modelName(e.modelindex), e.frame, {e.origin[0], e.origin[1], e.origin[2]}, {e.angles[0], e.angles[1], e.angles[2]}};
        se.number = kRdMaxEdicts + static_cast<int>(i);
        se.skinnum = e.skinnum;
        effectLight(e.effects, e.origin, out);
        if (!se.model.empty()) out.entities.push_back(std::move(se));
    }
    for (int j = 0; j < kMaxClients; j++) {  // every current player glows, the followed one too
        if (!playerCurrent(p, j)) continue;
        const Motion::Pose o = pose(j);
        if (opt.powerupGlow == 1 || (opt.powerupGlow == 2 && j != track)) {
            const size_t before = out.lights.size();
            effectLight(p.playerStates[j].effects, o.origin, out);
            for (size_t k = before; k < out.lights.size(); k++) for (float& c : out.lights[k].color) c *= opt.glowScale;
        }
        if (opt.muzzleFlash != 0 && !(opt.muzzleFlash == 2 && j == track) && p.muzzleFlash[j] >= 0 && now >= p.muzzleFlash[j] && now - p.muzzleFlash[j] < 0.1) {  // CL_MuzzleFlash
            const float yaw = o.angles[1] / 57.29578f, pitch = o.angles[0] / 57.29578f;
            const float fwd[3] = {std::cos(pitch) * std::cos(yaw), std::cos(pitch) * std::sin(yaw), -std::sin(pitch)};
            out.lights.push_back({{o.origin[0] + 18 * fwd[0], o.origin[1] + 18 * fwd[1], o.origin[2] + 16 + 18 * fwd[2]}, 200, {1.25f * opt.muzzleScale, 0.98f * opt.muzzleScale, 0.65f * opt.muzzleScale}});
        }
    }
    for (const SvcParser::Explosion& x : p.explosions) {  // CL_UpdateExplosions: frame = 10 * age; past the last frame Assets skips it
        if (x.start < 0 || now < x.start || now - x.start >= 1) continue;
        if (now - x.start < 0.5 && opt.explosionLight > 0)  // CL_ParseTEnt: radius 350, decay 300 per second, gone after 0.5 s
            out.lights.push_back({{x.pos[0], x.pos[1], x.pos[2]}, static_cast<float>(150 + 200 * std::min(opt.explosionLight, 1.0f) - 300 * (now - x.start)), {opt.greenExplosions ? 0.48f : 1.35f, opt.greenExplosions ? 1.35f : 0.88f, 0.48f}});
        if (opt.explosionSprite) out.entities.push_back({"progs/s_explod.spr", static_cast<int>((now - x.start) * 10), {x.pos[0], x.pos[1], x.pos[2]}, {0, 0, 0}});
    }
    std::optional<Solids> solids;
    static std::minstd_rand dice;
    out.beamEnds.resize(p.beams.size());
    for (size_t bi = 0; bi < p.beams.size(); bi++) {  // CL_UpdateBeams: 30-unit bolt segments from start to end
        const Beam& b = p.beams[bi];
        out.beamEnds[bi] = {b.end[0], b.end[1], b.end[2]};
        if (b.endTime < now || b.type < 1 || b.type > 3) continue;
        float start[3] = {b.start[0], b.start[1], b.start[2]}, *end = out.beamEnds[bi].data();
        const int shooter = b.entity >= 1 && b.entity <= kMaxClients && playerCurrent(p, b.entity - 1) ? b.entity - 1 : -1;
        if (shooter >= 0 && m) {
            const Motion::Pose at = pose(shooter);
            for (int k = 0; k < 3; k++) start[k] = at.origin[k] + (k == 2 ? 16 : 0);
            if (opt.world && opt.fakeShaft > 0) {
                if (!solids) solids = solidsOf(p);
                aimBolt(*opt.world, *solids, at.origin, at.angles, opt.fakeShaft, end);
            }
        }
        if (shooter >= 0 && shooter == track)  // the followed player shoots from the eye
            for (int k = 0; k < 3; k++) start[k] = out.eye[k] - (k == 2 ? 22 : 0);
        out.lights.push_back({{end[0], end[1], end[2]}, 180, {0.6f, 0.85f, 1.6f}, true});
        float dist[3] = {end[0] - start[0], end[1] - start[1], end[2] - start[2]};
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
        const size_t roll = bi * 59 + (m ? dice() % 360 : 0);  // QW rolls the bolt at random every frame; captures (no motion) do not
        for (int seg = 0; d > 0 && seg < 128; seg++, d -= 30) {  // ponytail: 128 segments (3840 units) cap
            out.entities.push_back({model, 0, {org[0], org[1], org[2]}, {pitch, yaw, static_cast<float>((seg * 137 + roll) % 360)}});
            for (int k = 0; k < 3; k++) org[k] += dist[k] * 30;
        }
    }
    for (int j = 0; j < kMaxClients; j++) {
        if ((j == track && !opt.trackedBody) || !playerCurrent(p, j)) continue;
        const PlayerState& o = p.playerStates[j];
        const Motion::Pose at = pose(j);
        // CL_LinkPlayers: the body pitches a third of the view pitch, the other way.
        SceneEntity se{modelName(o.modelindex), o.frame, {at.origin[0], at.origin[1], at.origin[2]}, {-at.angles[0] / 3, at.angles[1], 0}};
        se.skinnum = o.skinnum;
        if (o.modelindex == p.playerModel && p.playerModel) {  // a PF_MODEL replacement keeps its own skin, like GLQW
            se.slot = j;
            se.colors = playerColors(p.players[j].userinfo);
            se.skin = playerSkinName(p.players[j].userinfo);
            se.effects = p.playerStates[j].effects;
        }
        if (opt.vwep && !opt.vwep->empty() && !opt.vwep->front().empty() && o.modelindex == p.playerModel && p.playerModel) {  // CL_AddVWepModel
            int held = o.weapon;
            if (p.mvd) {
                static const char* const kHeld[] = {"v_axe", "v_shot", "v_shot2", "v_nail", "v_nail2", "v_rock", "v_rock2", "v_light"};
                const std::string view = modelName(p.playerStats[static_cast<size_t>(j)][2]);
                for (int k = 0; k < 8; k++)
                    if (view == std::string("progs/") + kHeld[k] + ".mdl") held = k + 1;
            }
            if (held > 0 && static_cast<size_t>(held) < opt.vwep->size() && !(*opt.vwep)[held].empty()) {
                se.model = opt.vwep->front() == "-" ? "" : opt.vwep->front();
                if ((*opt.vwep)[held] != "-") {
                    SceneEntity w{(*opt.vwep)[held], se.frame};
                    for (int k = 0; k < 3; k++) { w.origin[k] = se.origin[k]; w.angles[k] = se.angles[k]; }
                    w.holder = j;
                    out.entities.push_back(std::move(w));
                }
            }
        }
        if (!se.model.empty()) out.entities.push_back(se);
    }
    // KTX's race: everyone runs the same way at once, so the others fade as they come near and go when on top of us.
    if (track >= 0 && racing(p))
        std::erase_if(out.entities, [&](SceneEntity& e) {
            if ((e.slot < 0 && e.holder < 0) || e.slot == track || e.holder == track) return false;
            const float away = std::hypot(e.origin[0] - out.eye[0], e.origin[1] - out.eye[1], e.origin[2] + 22 - out.eye[2]);
            e.alpha = std::min(away, 256.0f) / 512;
            return away < 24;
        });
}

static bool isNail(const std::string& model) { return model == "progs/spike.mdl" || model == "progs/s_spike.mdl"; }

void filterScene(const SceneFilter& f, Scene& s) {
    std::erase_if(s.entities, [&](const SceneEntity& e) {
        if (e.inHand) return false;
        if (isBody(e.model) || e.holder >= 0) {  // frames 41 to 102 are the deaths; these are the last of each
            const int i = e.frame;
            if (f.deadBodies >= 2) return i >= 41 && i <= 102;
            return f.deadBodies == 1 && (i == 49 || i == 60 || i == 69 || i == 84 || i == 93 || i == 102);
        }
        if (f.gibs && (e.model == "progs/h_player.mdl" || e.model == "progs/gib1.mdl" || e.model == "progs/gib2.mdl" || e.model == "progs/gib3.mdl")) return true;
        if (f.backpacks && e.model == "progs/backpack.mdl") return true;
        if (f.nails && isNail(e.model)) return true;
        if (f.rockets && e.model == "progs/missile.mdl") return true;
        return f.flames && flameKind(e) != 0;
    });
}

void leaveOutAround(const float camera[3], Scene& s) {
    std::erase_if(s.entities, [&](const SceneEntity& e) {
        if (e.inHand || e.model.rfind("progs/", 0) != 0) return false;
        const std::string_view n = std::string_view(e.model).substr(6);
        const bool mark = isBody(e.model) && e.slot < 0 && !(e.frame >= 41 && e.frame <= 102);
        const bool item = n.rfind("g_", 0) == 0 || n.ends_with("_key.mdl") || n == "armor.mdl" || n == "backpack.mdl" || n == "quaddama.mdl" || n == "invulner.mdl" || n == "invisibl.mdl" || n == "suit.mdl";
        if (!mark && !item) return false;
        const float up = camera[2] - e.origin[2];
        return std::hypot(camera[0] - e.origin[0], camera[1] - e.origin[1]) < 26 && up > (mark ? -30.0f : -12.0f) && up < (mark ? 40.0f : 60.0f);
    });
}

void hideTrackedEyes(Scene& s) {
    if (s.tracked < 0) return;
    std::erase_if(s.entities, [&](const SceneEntity& e) {
        return e.model == "progs/eyes.mdl" && std::hypot(e.origin[0] - s.eye[0], e.origin[1] - s.eye[1], e.origin[2] - s.eye[2]) < 40;
    });
}

void colorProjectiles(const ProjectileColors& c, Scene& s) {
    for (SceneEntity& e : s.entities) {
        const ProjectileColor* p = e.model.rfind("progs/bolt", 0) == 0 ? &c.lightning : e.model == "progs/missile.mdl" ? &c.rocket : e.model == "progs/grenade.mdl" ? &c.grenade : isNail(e.model) ? &c.spike : nullptr;
        if (p && p->color >= 0) e.tint = p->color, e.tintMode = 0, e.shines = p->shines;
    }
}

void rocketsAsGrenades(Scene& s) {
    for (SceneEntity& e : s.entities) if (e.model == "progs/missile.mdl") e.model = "progs/grenade.mdl";
}

}  // namespace qw

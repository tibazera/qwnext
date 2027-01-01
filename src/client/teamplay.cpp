#include "client/teamplay.h"
#include "client/number.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <ctime>
#include <sstream>

#include "proto/qwchar.h"
#include "world/pmove.h"

namespace qw {

namespace {
enum : uint32_t {
    kQuad = 1u << 0, kPent = 1u << 1, kRing = 1u << 2, kSuit = 1u << 3, kRa = 1u << 4, kYa = 1u << 5, kGa = 1u << 6, kMh = 1u << 7, kHealth = 1u << 8,
    kLg = 1u << 9, kRl = 1u << 10, kGl = 1u << 11, kSng = 1u << 12, kNg = 1u << 13, kSsg = 1u << 14, kPack = 1u << 15, kCells = 1u << 16, kRockets = 1u << 17,
    kNails = 1u << 18, kShells = 1u << 19, kFlag = 1u << 20, kTeammate = 1u << 21, kEnemy = 1u << 22, kEyes = 1u << 23, kQuaded = 1u << 24, kPented = 1u << 25,
    kPlayers = kTeammate | kEnemy | kEyes,
    kPowerups = kQuad | kPent | kRing | kSuit, kArmor = kRa | kYa | kGa, kWeapons = kLg | kRl | kGl | kSng | kSsg, kAmmo = kCells | kRockets | kNails | kShells
};
constexpr uint32_t kTell = kPowerups | kArmor | kWeapons | kMh | kPack | kRockets | kCells | kFlag | kPlayers;  // ezQuake's "default"
constexpr const char* kItemNames[26] = {"quad", "pent", "ring", "suit", "ra", "ya", "ga", "mh", "health", "lg", "rl", "gl", "sng", "ng", "ssg", "pack", "cells", "rockets",
                                        "nails", "shells", "flag", "teammate", "enemy", "eyes", "quaded", "pented"};

struct Thing { uint32_t flag; const char* name; const char* model; float offset[3]; float radius; };
const Thing kThings[] = {
    {kQuad, "quad", "progs/quaddama.mdl", {0, 0, 24}, 25}, {kPent, "pent", "progs/invulner.mdl", {0, 0, 22}, 25}, {kRing, "ring", "progs/invisibl.mdl", {0, 0, 16}, 12},
    {kSuit, "suit", "progs/suit.mdl", {0, 0, 24}, 20}, {kLg, "lg", "progs/g_light.mdl", {0, 0, 30}, 20}, {kRl, "rl", "progs/g_rock2.mdl", {0, 0, 30}, 20},
    {kGl, "gl", "progs/g_rock.mdl", {0, 0, 30}, 20}, {kSng, "sng", "progs/g_nail2.mdl", {0, 0, 30}, 20}, {kNg, "ng", "progs/g_nail.mdl", {0, 0, 30}, 20},
    {kSsg, "ssg", "progs/g_shot.mdl", {0, 0, 30}, 20}, {kCells, "cells", "maps/b_batt0.bsp", {16, 16, 24}, 18}, {kCells, "cells", "maps/b_batt1.bsp", {16, 16, 24}, 18},
    {kRockets, "rockets", "maps/b_rock0.bsp", {8, 8, 20}, 18}, {kRockets, "rockets", "maps/b_rock1.bsp", {16, 8, 20}, 18}, {kNails, "nails", "maps/b_nail0.bsp", {16, 16, 10}, 18},
    {kNails, "nails", "maps/b_nail1.bsp", {16, 16, 10}, 18}, {kShells, "shells", "maps/b_shell0.bsp", {16, 16, 10}, 18}, {kShells, "shells", "maps/b_shell1.bsp", {16, 16, 10}, 18},
    {kHealth, "health", "maps/b_bh10.bsp", {16, 16, 8}, 18}, {kHealth, "health", "maps/b_bh25.bsp", {16, 16, 8}, 18}, {kMh, "mh", "maps/b_bh100.bsp", {16, 16, 14}, 20},
    {kPack, "backpack", "progs/backpack.mdl", {0, 0, 18}, 18}, {kFlag, "flag", "progs/flag.mdl", {0, 0, 14}, 25}, {kArmor, "", "progs/armor.mdl", {0, 0, 24}, 22}};

constexpr int kStatHealth = 0, kStatAmmo = 3, kStatArmor = 4, kStatShells = 6, kStatNails = 7, kStatRockets = 8, kStatCells = 9, kStatWeapon = 10, kStatItems = 15;
constexpr int kItGa = 8192, kItYa = 16384, kItRa = 32768, kItRing = 524288, kItPent = 1048576, kItQuad = 4194304;
constexpr int kGunItems[9] = {0, 4096, 1, 2, 4, 8, 16, 32, 64};
constexpr const char* kGunNames[9] = {"none", "axe", "sg", "ssg", "ng", "sng", "gl", "rl", "lg"};

std::string clock(const char* format) {
    const std::time_t t = std::time(nullptr);
    char b[64] = "";
    if (const std::tm* tm = std::localtime(&t)) std::strftime(b, sizeof b, format, tm);
    return b;
}
}  // namespace

int ItemList::rankOf(uint32_t flag) const {
    int best = 0;
    for (size_t i = 0; i < rank.size(); ++i)
        if ((flag >> i & 1) && rank[i] && (!best || rank[i] < best)) best = rank[i];
    return best;
}

ItemList itemList(const std::string& text, bool pointing) {
    ItemList out;
    std::istringstream in(lowerName(text));
    int place = 0;
    bool off = false;
    for (std::string w; in >> w;) {
        ++place;
        if (w[0] == '+' || w[0] == '-') off = w[0] == '-', w.erase(0, 1);  // the sign holds until the next one
        uint32_t flag = w == "armor" ? kArmor : w == "weapons" ? kWeapons : w == "powerups" ? kPowerups : w == "ammo" ? kAmmo : w == "players" ? kPlayers
                      : w == "default" ? kTell : w == "all" ? (1u << 26) - 1 : 0;
        for (size_t i = 0; i < 26; ++i) if (w == kItemNames[i]) flag = 1u << i;
        if (!pointing) flag &= ~kPlayers;
        out.flags = off ? out.flags & ~flag : out.flags | flag;
        for (size_t i = 0; i < 26; ++i) if (flag >> i & 1) out.rank[i] = off ? 0 : place;
    }
    return out;
}

std::string editItemList(const std::string& now, const std::vector<std::string>& words) {
    std::string out;
    const auto add = [&](const std::string& w) { out += (out.empty() ? "" : " ") + w; };
    if (!words.empty() && !words[0].empty() && (words[0][0] == '+' || words[0][0] == '-')) {
        std::vector<std::string> bare;
        for (const std::string& w : words) bare.push_back(lowerName(w.substr(!w.empty() && (w[0] == '+' || w[0] == '-'))));
        std::istringstream in(now);
        char sign = '+';
        for (std::string w; in >> w;) {  // what is said again goes to its new place, so that the text does not grow for ever
            if (w[0] == '+' || w[0] == '-') sign = w[0], w.erase(0, 1);
            if (std::find(bare.begin(), bare.end(), w) == bare.end()) add((sign == '-' || !out.empty() ? std::string(1, sign) : "") + w);
        }
    }
    for (const std::string& w : words) add(lowerName(w));
    return out;
}

std::string itemNames(const std::string& text, bool pointing) {
    const ItemList l = itemList(text, pointing);
    std::string out;
    for (size_t i = 0; i < 26; ++i) if (l.flags >> i & 1) out += (out.empty() ? "" : " ") + std::string(kItemNames[i]);
    return out.empty() ? "none" : out;
}

std::vector<LocPoint> readLocs(const std::string& text) {
    std::vector<LocPoint> out;
    std::istringstream lines(text);
    for (std::string l; std::getline(lines, l) && out.size() < 8192;) {
        std::istringstream in(l);
        LocPoint p;
        if (!(in >> p.at[0] >> p.at[1] >> p.at[2])) continue;  // comments and empty lines too
        std::getline(in >> std::ws, p.name);
        while (!p.name.empty() && (p.name.back() == '\r' || p.name.back() == ' ')) p.name.pop_back();
        for (float& v : p.at) v /= 8;
        if (!p.name.empty() && p.name.size() <= 64) out.push_back(p);
    }
    return out;
}

std::string Teamplay::location(const float at[3]) const {
    const LocPoint* best = nullptr;
    float bestD = 0;
    for (const LocPoint& p : locs) {
        const float d = (p.at[0] - at[0]) * (p.at[0] - at[0]) + (p.at[1] - at[1]) * (p.at[1] - at[1]) + (p.at[2] - at[2]) * (p.at[2] - at[2]);
        if (!best || d < bestD) best = &p, bestD = d;
    }
    if (!best) return name("someplace");
    std::string out;
    static const char* const kWords[] = {"separator", "ssg", "sng", "ng", "gl", "rl", "lg", "ga", "ya", "ra", "quad", "pent", "ring", "suit", "mh"};
    for (size_t i = 0; i < best->name.size();) {
        const char* word = nullptr;
        if (lowerName(best->name.substr(i, 10)) == "$loc_name_")
            for (const char* w : kWords)
                if (!word && lowerName(best->name.substr(i + 10, std::string(w).size())) == w) word = w;
        if (!word) { out += best->name[i++]; continue; }
        const std::string w = word;
        out += cvar_("loc_name_" + w).value_or(w == "separator" ? "-" : w == "mh" ? "mega" : w);
        i += 10 + w.size();
    }
    return out;
}

std::string Teamplay::locationColor(const std::string& word) const {
    static const std::map<std::string, const char*> kColors = {{"ra", "f00"}, {"ya", "ff0"}, {"ga", "0b0"}, {"quad", "05f"}, {"pent", "f00"}, {"ring", "ff0"}, {"mh", "0a0"},
        {"rl", "f13"}, {"lg", "2aa"}, {"gl", "f82"}, {"sng", "c7f"}, {"ng", "c7f"}, {"ssg", "db7"}, {"sg", "db7"}, {"suit", "0d8"},
        {"water", "4af"}, {"lava", "f60"}, {"slime", "8c0"}, {"tele", "b6f"}};
    std::string w = lowerName(word);
    if (w == "mega") w = "mh";
    const auto it = kColors.find(w);
    if (it == kColors.end()) return {};
    const std::string own = cvar_("tp_name_" + w).value_or("");  // the player's own colour for that item
    const size_t c = own.find("&c");
    if (c != std::string::npos && own.size() >= c + 5 && own.find_first_not_of("0123456789abcdefABCDEF", c + 2) >= c + 5) return own.substr(c + 2, 3);
    return it->second;
}

std::string Teamplay::coloredLocation(const std::string& place) const {
    if (cvar_("tp_loc_color").value_or("0") == "0" || place.empty() || place.find("&c") != std::string::npos) return place;
    std::string out;
    bool any = false;
    for (size_t i = 0; i < place.size();) {
        size_t end = i;
        while (end < place.size() && std::isalnum(static_cast<unsigned char>(place[end]))) ++end;
        if (end == i) { out += place[i++]; continue; }
        const std::string word = place.substr(i, end - i), color = locationColor(word);
        out += color.empty() ? word : "&c" + color + word + "&cfff";
        any |= !color.empty();
        i = end;
    }
    return any ? out : "&cfc8" + place + "&cfff";
}

void Teamplay::taken(uint32_t flag, const std::string& what, std::vector<std::string>& events) {
    const ItemList tells = itemList(cvar_("tp_took").value_or("default"), false), keeps = itemList(cvar_("tp_pickup").value_or("default"), false);
    if (deathmatch_ == 4) flag &= ~(kAmmo | kWeapons);
    if (!((tells.flags | keeps.flags) & flag)) return;
    const int rank = tells.rankOf(flag), old = tells.rankOf(tookFlag_);
    const bool fresh = now_ - tookAt_ <= qw::numberOf(cvar_("tp_tooktimeout").value_or("15").c_str());
    if (!fresh || !number("tp_tookpriorities") || !old || (rank && rank <= old)) {  // else the better thing taken before stays
        tookFlag_ = flag;
        took_ = what;
        tookLoc_ = location(at_);
        tookAt_ = now_;
    }
    if (tells.flags & flag) events.push_back("f_took");
}

std::vector<std::string> Teamplay::frame(const SvcParser& p, const Scene& scene, const float at[3], const float angles[3], const Collision* map,
                                         const std::vector<std::string>& sounds, double now) {
    std::vector<std::string> events;
    if (now < now_ || p.levelname + p.models[p.models.size() > 1 ? 1 : 0] != map_) {  // another game: nothing taken, nobody dead
        const Lookup cvar = cvar_;
        std::vector<LocPoint> keep = std::move(locs);
        *this = Teamplay(cvar);
        locs = std::move(keep);
        map_ = p.levelname + p.models[p.models.size() > 1 ? 1 : 0];
    }
    last_ = stats_;
    stats_ = p.stats;
    now_ = now;
    world_ = map;
    for (int k = 0; k < 3; ++k) at_[k] = at[k], angles_[k] = angles[k];
    const std::string& mine = p.players[p.playernum].userinfo;
    player_ = infoStr(mine, "name");
    const auto rule = [&](const char* k) { const auto it = p.serverinfo.find(k); return it == p.serverinfo.end() ? 0 : std::atoi(it->second.c_str()); };
    teamGame_ = rule("teamplay") != 0;
    deathmatch_ = rule("deathmatch");
    teams_[0] = teams_[1] = "";
    for (const PlayerInfo& pi : p.players) {
        const std::string t = infoStr(pi.userinfo, "team");
        if (t.empty() || infoStr(pi.userinfo, "*spectator") == "1" || t == teams_[0] || t == teams_[1]) continue;
        if (teams_[0].empty()) teams_[0] = t; else if (teams_[1].empty()) teams_[1] = t;
    }
    if (teams_[1] < teams_[0] && !teams_[1].empty()) std::swap(teams_[0], teams_[1]);

    // The nearest item of these kinds before it went away.
    const auto nearest = [&](uint32_t flags) -> const Seen* {
        const Seen* best = nullptr;
        float bestD = 100 * 100;
        for (const Seen& s : seen_) {
            const float d = (s.center[0] - at_[0]) * (s.center[0] - at_[0]) + (s.center[1] - at_[1]) * (s.center[1] - at_[1]) + (s.center[2] - at_[2]) * (s.center[2] - at_[2]);
            if ((s.flag & flags) && d <= bestD) best = &s, bestD = d;
        }
        return best;
    };
    for (const std::string& s : sounds) {
        const Seen* it = nullptr;
        if (s == "items/damage.wav") taken(kQuad, name("quad"), events);
        else if (s == "items/protect.wav") taken(kPent, name("pent"), events);
        else if (s == "items/inv1.wav") taken(kRing, name("ring"), events);
        else if (s == "items/suit.wav") taken(kSuit, name("suit"), events);
        else if (s == "items/r_item2.wav") taken(kMh, name("mh"), events);
        else if (s == "weapons/pkup.wav") it = nearest(kWeapons | kNg);
        else if (s == "weapons/lock4.wav") it = nearest(kAmmo | kPack);
        else if (s == "items/armor1.wav") {
            it = nearest(kArmor);
            const int a = stats_[kStatArmor];
            if (!it && (a == 100 || a == 150 || a == 200)) taken(a == 100 ? kGa : a == 150 ? kYa : kRa, name(a == 100 ? "ga" : a == 150 ? "ya" : "ra"), events);
        }
        if (it) taken(it->flag, it->name, events);
    }

    const bool alive = stats_[kStatHealth] > 0;
    if (alive && !alive_) events.push_back(started_ ? "f_respawn" : "f_spawn"), started_ = true;
    if (!alive && alive_) {
        diedAt_ = now;
        deathLoc_ = location(at_);
        if (heldWeapon(last_) >= 7) droppedAt_ = now, dropLoc_ = deathLoc_;
        events.push_back("f_death");
    }
    if (alive && alive_ && stats_[kStatWeapon] != last_[kStatWeapon]) events.push_back("f_weaponchange");
    alive_ = alive;

    // What is in sight now.
    seen_.clear();
    for (const SceneEntity& e : scene.entities)
        for (const Thing& t : kThings) {
            if (e.model != t.model) continue;
            Seen s{t.flag, t.name, {e.origin[0], e.origin[1], e.origin[2]}, {e.origin[0] + t.offset[0], e.origin[1] + t.offset[1], e.origin[2] + t.offset[2]}, t.radius};
            if (s.flag == kArmor) s.flag = e.skinnum == 0 ? kGa : e.skinnum == 1 ? kYa : kRa, s.name = e.skinnum == 0 ? "ga" : e.skinnum == 1 ? "ya" : "ra";
            s.name = name(s.name.c_str());
            seen_.push_back(s);
            break;
        }
    const std::string team = infoStr(mine, "team");
    for (int k = 0; k < kMaxClients; ++k) {
        if (k == p.playernum || !playerCurrent(p, k)) continue;
        const PlayerState& st = p.playerStates[k];
        const std::string model = st.modelindex >= 0 && static_cast<size_t>(st.modelindex) < p.models.size() ? p.models[st.modelindex] : "";
        if ((st.flags & kPfDead) || model == "progs/h_player.mdl") continue;
        const bool eyes = model == "progs/eyes.mdl", mate = teamGame_ && !team.empty() && infoStr(p.players[k].userinfo, "team") == team;
        const bool quad = st.effects & 64, pent = st.effects & 128;
        std::string n = eyes ? name("eyes") : !mate ? name("enemy") : name("teammate").empty() ? infoStr(p.players[k].userinfo, "name") : name("teammate");
        if (pent) n = name("pented") + " " + n;
        if (quad) n = name("quaded") + " " + n;
        seen_.push_back({(eyes ? kEyes : mate ? kTeammate : kEnemy) | (quad ? kQuaded : 0) | (pent ? kPented : 0), n,
                         {st.origin[0], st.origin[1], st.origin[2]}, {st.origin[0], st.origin[1], st.origin[2] + 30}, quad || pent ? 200.0f : 27.0f});
        if (!mate && (quad || pent || eyes)) powers_ = (quad ? kQuad : 0) | (pent ? kPent : 0) | (eyes ? kRing : 0), powersAt_ = now;
    }
    return events;
}

// The thing nearest to where the player looks, among those not behind a wall.
void Teamplay::look() {
    if (pointAt_ == now_) return;
    pointAt_ = now_;
    pointFlag_ = 0;
    point_ = name("nothing");
    pointLoc_.clear();
    const float rad = 3.14159265f / 180, cp = std::cos(angles_[0] * rad), sp = std::sin(angles_[0] * rad), cy = std::cos(angles_[1] * rad), sy = std::sin(angles_[1] * rad);
    const float fwd[3] = {cp * cy, cp * sy, -sp}, right[3] = {sy, -cy, 0}, up[3] = {sp * cy, sp * sy, cp}, eye[3] = {at_[0], at_[1], at_[2] + 22};
    const ItemList points = itemList(cvar_("tp_point").value_or("default"), true);
    const bool byRank = number("tp_pointpriorities") != 0;
    uint32_t wanted = points.flags;
    if (deathmatch_ == 4) wanted &= ~kAmmo;
    if (deathmatch_ > 1 && deathmatch_ <= 4) wanted &= ~kWeapons;
    static const std::vector<Collision::Physent> worldOnly(1);
    float best = -1;
    for (const Seen& s : seen_) {
        if (!(s.flag & wanted)) continue;
        const float dir[3] = {s.center[0] - eye[0], s.center[1] - eye[1], s.center[2] - eye[2]};
        const float dist = dir[0] * fwd[0] + dir[1] * fwd[1] + dir[2] * fwd[2];
        if (dist < 10) continue;
        const float miss = std::hypot(fwd[0] * dist - dir[0], fwd[1] * dist - dir[1], fwd[2] * dist - dir[2]);
        if (miss > 300 || miss > dist * (byRank ? 0.55f : 1.7f)) continue;
        const float rank = (dist < 375 ? miss * (dist * 0.0016f + 0.3f) : miss) + (byRank ? 1000.0f * static_cast<float>(points.rankOf(s.flag)) : 0);  // miss is below 300
        if (best >= 0 && rank >= best) continue;
        bool visible = dist <= s.radius || !world_;
        const float sides[5][3] = {{0, 0, 0}, {right[0], right[1], right[2]}, {-right[0], -right[1], -right[2]}, {up[0], up[1], up[2]}, {-up[0] / 2, -up[1] / 2, -up[2] / 2}};
        for (int k = 0; k < 5 && !visible; ++k) {
            float to[3], len = 0;
            for (int a = 0; a < 3; ++a) to[a] = s.center[a] + sides[k][a] * s.radius, len += (eye[a] - to[a]) * (eye[a] - to[a]);
            len = std::sqrt(len);
            for (int a = 0; a < 3; ++a) to[a] += (eye[a] - to[a]) / len * s.radius;
            visible = world_->traceLine(worldOnly, eye, to).fraction == 1;
        }
        if (!visible) continue;
        best = rank;
        pointFlag_ = s.flag;
        point_ = s.name;
        pointLoc_ = location(s.at);
    }
}

std::string Teamplay::list(const std::vector<std::string>& parts) const {
    if (parts.empty()) return name("none");
    std::string out;
    for (size_t i = 0; i < parts.size(); ++i) out += (i ? name("separator") : "") + parts[i];
    return out;
}

std::string Teamplay::weapon(int n) const { return name(kGunNames[n]); }

std::string Teamplay::powerups(bool colours) const {
    std::vector<std::string> have;
    const int items = stats_[kStatItems];
    if (items & kItQuad) have.push_back(name("quad"));
    if (items & kItPent) have.push_back(name("pent"));
    if (items & kItRing) have.push_back(name("ring"));
    if (!colours) return list(have);
    std::string out;
    for (const std::string& h : have) out += h;
    return out;
}

std::string Teamplay::need(uint32_t& flags, bool rl) const {
    std::vector<std::string> parts;
    const int items = stats_[kStatItems], armor = stats_[kStatArmor];
    flags = 0;
    const int least = items & kItGa ? number("tp_need_ga") : items & kItYa ? number("tp_need_ya") : items & kItRa ? number("tp_need_ra")
                                    : std::max({number("tp_need_ga"), number("tp_need_ya"), number("tp_need_ra")}) ? 1 << 20 : 0;
    if (armor < least) parts.push_back(name("armor")), flags |= kArmor;
    if (stats_[kStatHealth] < number("tp_need_health")) parts.push_back(name("health")), flags |= kHealth;
    int gun = 0;
    const std::string good = cvar_("tp_need_weapon").value_or("87");
    for (const char c : good)  // the first of the list that the player has
        if (!gun && c >= '2' && c <= '8' && (items & kGunItems[c - '0'])) gun = c - '0';
    if (!gun) parts.push_back(name("weapon")), flags |= kWeapons;
    else {
        if (rl && number("tp_need_rl") && !(items & kGunItems[7])) parts.push_back(name("rl")), flags |= kRl;
        const auto low = [&](int stat, const char* what, uint32_t flag) {
            if (stats_[static_cast<size_t>(stat)] < number((std::string("tp_need_") + what).c_str())) parts.push_back(name(what)), flags |= flag;
        };
        if (gun <= 3) low(kStatShells, "shells", kShells);
        else if (gun <= 5) low(kStatNails, "nails", kNails);
        else if (gun <= 7) low(kStatRockets, "rockets", kRockets);
        else low(kStatCells, "cells", kCells);
    }
    return parts.empty() ? name("nothing") : list(parts);
}

const std::vector<std::string>& Teamplay::macroNames() {
    static const std::vector<std::string> names = {
        "ammo", "armor", "armortype", "bestammo", "bestweapon", "cells", "colored_armor", "colored_powerups", "colored_short_powerups", "date", "dateiso", "deathloc", "droploc",
        "droptime", "health", "lastloc", "lastpowerup", "ledpoint", "ledstatus", "location", "nails", "need", "point", "pointatloc", "pointloc", "powerups", "qt", "rand",
        "rockets", "shells", "time", "timestamp", "took", "tookatloc", "tookloc", "tp_powerups", "weapon", "weapons"};
    return names;
}

std::optional<std::string> Teamplay::macro(const std::string& n) {
    const int items = stats_[kStatItems];
    const auto stat = [&](int s) { return std::to_string(stats_[static_cast<size_t>(s)]); };
    const auto coloured = [&]() -> std::string {
        const char* c = items & kItGa ? "0b0" : items & kItYa ? "ff0" : items & kItRa ? "e00" : nullptr;
        return c ? "{&c" + std::string(c) + stat(kStatArmor) + "&cfff}" : "0";
    };
    const auto best = [&] {
        for (const std::string& order : {cvar_("tp_weapon_order").value_or(""), std::string("78654321")})
            for (const char c : order)
                if (c >= '1' && c <= '8' && (items & kGunItems[c - '0'])) return c - '0';
        return 0;
    };
    const auto ammoOf = [&](int gun) { return gun < 2 ? "0" : stat(gun <= 3 ? kStatShells : gun <= 5 ? kStatNails : gun <= 7 ? kStatRockets : kStatCells); };
    const auto within = [&](double at, const char* timeout) { return now_ - at <= qw::numberOf(cvar_(timeout).value_or("15").c_str()); };
    const bool took = within(tookAt_, "tp_tooktimeout"), justDied = now_ - diedAt_ <= 5;
    const auto say = [&](const std::string& s) { reported_ = s; return coloredLocation(s); };
    const auto pointLoc = [&] { look(); return pointLoc_.empty() ? say(location(at_)) : coloredLocation(pointLoc_); };

    if (n == "qt") return "\"";
    if (n == "health") return stat(kStatHealth);
    if (n == "armor") return stat(kStatArmor);
    if (n == "shells") return stat(kStatShells);
    if (n == "nails") return stat(kStatNails);
    if (n == "rockets") return stat(kStatRockets);
    if (n == "cells") return stat(kStatCells);
    if (n == "ammo") return stat(kStatAmmo);
    if (n == "armortype") return items & kItGa ? name("armortype_ga") : items & kItYa ? name("armortype_ya") : items & kItRa ? name("armortype_ra") : name("none");
    if (n == "colored_armor") return coloured();
    if (n == "colored_powerups") return powerups(true);
    if (n == "colored_short_powerups" || (n == "tp_powerups" && number("tp_poweruptextstyle")))
        return std::string(items & kItQuad ? "{&c03fq&cfff}" : "") + (items & kItRing ? "{&cff0r&cfff}" : "") + (items & kItPent ? "{&ce00p&cfff}" : "");
    if (n == "tp_powerups") return powerups(true);
    if (n == "powerups") return powerups(false);
    if (n == "weapon") return weapon(heldWeapon(stats_));
    if (n == "bestweapon") return weapon(best());
    if (n == "bestammo") return ammoOf(best());
    if (n == "weapons") {
        std::vector<std::string> have;
        for (int g = 8; g >= 1; --g) if (items & kGunItems[g]) have.push_back(weapon(g));
        return list(have);
    }
    if (n == "location") return say(location(at_));
    if (n == "lastloc") return say(justDied ? deathLoc_ : location(at_));
    if (n == "deathloc") return deathLoc_.empty() ? name("someplace") : coloredLocation(deathLoc_);
    if (n == "droploc") return dropLoc_.empty() ? name("someplace") : coloredLocation(dropLoc_);
    if (n == "droptime") return std::to_string(dropLoc_.empty() ? -1 : static_cast<int>(now_ - droppedAt_));
    if ((n == "took" || n == "tookatloc") && !took && number("tp_tooksilent")) silent = true;
    if (n == "point" || n == "pointatloc") { look(); if (!pointFlag_ && number("tp_pointsilent")) silent = true; }
    if (n == "took") return took ? took_ : name("nothing");
    if (n == "tookloc") return took ? coloredLocation(tookLoc_) : name("someplace");
    if (n == "tookatloc") return took ? took_ + " " + name("at") + " " + coloredLocation(tookLoc_) : name("nothing");
    if (n == "point") { look(); return point_; }
    if (n == "pointloc") return pointLoc();
    if (n == "pointatloc") { const std::string where = pointLoc(); return point_ + " " + name("at") + " " + where; }
    if (n == "ledpoint") { look(); return name(pointFlag_ & kTeammate ? "status_green" : pointFlag_ & (kEnemy | kEyes) ? "status_red" : pointFlag_ & (kPowerups | kFlag) ? "status_blue" : "status_yellow"); }
    uint32_t flags = 0;
    if (n == "need") return need(flags);
    if (n == "ledstatus") {
        need(flags, false);
        int count = 0;
        for (const uint32_t f : {kArmor, kHealth, kWeapons, kAmmo}) count += (flags & f) != 0;
        return name(!count ? "status_green" : count == 1 ? "status_yellow" : "status_red");
    }
    if (n == "lastpowerup") {
        if (now_ - powersAt_ > 5) return name("quad");
        std::vector<std::string> had;
        if (powers_ & kQuad) had.push_back(name("quad"));
        if (powers_ & kPent) had.push_back(name("pent"));
        if (powers_ & kRing) had.push_back(name("ring"));
        return list(had);
    }
    if (n == "time") return clock("%H:%M");
    if (n == "date") return clock("%d.%m.%y");
    if (n == "dateiso") return clock("%Y-%m-%d_%H-%M");
    if (n == "timestamp") return clock("%Y%m%d-%H%M");
    if (n == "team1" || n == "team2") { const std::string& t = teams_[n == "team2"]; return t.empty() ? n : t; }
    if (n == "rand") return numberText(static_cast<double>(std::rand()) / RAND_MAX);
    return std::nullopt;
}

std::string Teamplay::letters(const std::string& s) {
    static const std::map<char, const char*> kLetters = {{'a', "armor"}, {'A', "armortype"}, {'c', "cells"}, {'d', "deathloc"}, {'h', "health"}, {'i', "tookatloc"}, {'l', "location"}, {'L', "lastloc"},
                                                         {'P', "powerups"}, {'p', "powerups"}, {'q', "lastpowerup"}, {'t', "pointatloc"}, {'j', "pointatloc"}, {'k', "tookatloc"}, {'m', "tookatloc"},
                                                         {'u', "need"}, {'x', "point"}, {'X', "took"}, {'y', "pointloc"}, {'Y', "tookloc"}};
    std::string out;
    for (size_t i = 0; i < s.size(); ++i) {
        const char c = s[i] == '%' && i + 1 < s.size() ? s[i + 1] : '\0';
        if (c == '[' && i + 3 < s.size() && s[i + 3] == ']' && std::string("ahpP").find(s[i + 2]) != std::string::npos) {  // %[h]: in brackets when low
            const char k = s[i + 2];
            const std::string type = *macro("armortype"), what = k == 'h' ? *macro("health") : k == 'a' ? (type == name("none") ? "a" : type) + ":" + *macro("armor") : *macro("powerups");
            const bool mark = k == 'h' ? stats_[kStatHealth] < 50 : k == 'a' ? stats_[kStatArmor] < 30 : what != name("none");
            out += mark ? "\x10" + what + "\x11" : k == 'h' || k == 'a' ? what : "";
            i += 3;
            continue;
        }
        const auto it = kLetters.find(c);
        if (it != kLetters.end()) out += *macro(it->second);
        else if (c == 'b') out += *macro("bestweapon") + ":" + *macro("bestammo");
        else if (c == 'w') out += *macro("weapon") + ":" + *macro("ammo");
        else if (c == 'r') out += reported_.empty() ? name("someplace") : coloredLocation(reported_);
        else if (c == '%') out += '%';
        else if (c && std::string("eEoOsnN").find(c) != std::string::npos) {}  // ponytail: player counts and hidden texts, which most servers forbid
        else { out += s[i]; continue; }
        ++i;
    }
    return out;
}

std::optional<std::string> Teamplay::message(const std::string& c) {
    const int items = stats_[kStatItems], held = heldWeapon(stats_);
    const bool dead = stats_[kStatHealth] < 1, rl = items & kGunItems[7], lg = items & kGunItems[8], power = items & (kItQuad | kItPent | kItRing);
    std::string nick;
    if (cvar_("cl_fakename").value_or("").empty()) {
        const std::string own = cvar_("nick").value_or("");
        nick = "$\\" + (own.empty() ? qwReadable(player_).substr(0, 3) : own) + cvar_("cl_fakename_suffix").value_or(": ");
    }
    const auto say = [&](const std::string& s) { return std::optional(nick + s); };
    const std::string none, powerup = power ? "$tp_powerups " : "", here = " $[{%l}$]";
    static const std::map<std::string, const char*> kPlain = {{"tp_msgyesok", "{yes/ok}"}, {"tp_msgnocancel", "{&cf00no/cancel&cfff}"}, {"tp_msgitemsoon", "item soon"}, {"tp_msgwaiting", "waiting"},
                                                              {"tp_msgslipped", "enemy slipped"}, {"tp_msgreplace", "replace"}, {"tp_msgtrick", "trick"}, {"tp_msgcoming", "coming"}};
    if (const auto it = kPlain.find(c); it != kPlain.end()) return say(powerup + it->second + here);
    if (c == "tp_msghelp") return say(powerup + "{&cff0help&cfff} {&cff0[&cfff}{%l}{&cff0]&cfff}");
    look();
    uint32_t lack = 0;
    need(lack);
    const bool wants = lack & (kHealth | kArmor | kRl | kWeapons | kRockets | kCells);
    if (c == "tp_msglost" || (dead && (c == "tp_msgreport" || (c == "tp_msgquaddead" && (items & kItQuad))))) {
        const std::string lost = (items & kItQuad) && dead ? name("quad") + " over " : "", gun = dead && held >= 7 ? "{&cf00DROPPED} $weapon" : lost.empty() ? "{&cf00lost&cfff}" : "";
        return say(lost + gun + (gun.empty() ? "" : " ") + "{&cf00[&cfff}{%d}{&cf00]&cfff}");
    }
    if (c == "tp_msgreport") {
        std::string guns, extra;
        if (rl) guns += name("rl") + ":$rockets ";
        if (lg) guns += name("lg") + ":$cells ";
        if (guns.empty()) guns = items & kGunItems[6] ? name("gl") + ":$rockets " : items & kGunItems[5] ? name("sng") + ":$nails " : items & kGunItems[3] ? name("ssg") + ":$shells " : "";
        if (!rl && stats_[kStatRockets] > 0) extra += " {&cf13r&cfff}:$rockets";
        if (!lg && stats_[kStatCells] > 0) extra += " {&c2aac&cfff}:$cells";
        return say(powerup + "$colored_armor/%h " + guns + "$[{%l}$]" + extra);
    }
    if (c == "tp_msgneed") {
        if (dead || !(lack & (kHealth | kArmor | kRl | kWeapons | kAmmo))) return none;
        return say((power ? "{&c0b0team&cfff} $tp_powerups " : "") + std::string("need %u") + here);
    }
    const bool quadNear = pointFlag_ & kQuaded, pentNear = pointFlag_ & kPented;
    const auto enemyPower = [&]() -> std::optional<std::string> {
        const std::string both = (quadNear ? name("quad") : "") + (pentNear ? name("pent") : "");
        if (pointFlag_ & kEyes) return say((quadNear ? name(pentNear ? "quaded" : "quad") : "") + (pentNear ? name(quadNear ? "pented" : "pent") : "") + name("eyes") + " at $[{%y}$]");
        if ((pointFlag_ & kEnemy) && !both.empty()) return say(name("enemy") + " " + both + " at $[{%y}$]");
        if (!(pointFlag_ & kEnemy) && power) return dead ? message("tp_msglost") : wants ? message("tp_msgneed") : say("{&c0b0team&cfff} $tp_powerups at $[{%y}$]");
        if ((pointFlag_ & kTeammate) && !both.empty()) return say("{&c0b0team&cfff} " + both + " at $[{%y}$]");
        return say(name("enemy") + " %q");
    };
    if (c == "tp_msgenemypwr") return enemyPower();
    if (c == "tp_msggetquad" || c == "tp_msggetpent") {
        const bool quad = c == "tp_msggetquad", seen = quad ? quadNear : pentNear;
        if ((pointFlag_ & kEyes) && seen) return none;  // friend or enemy? it does not show
        return (items & (quad ? kItQuad : kItPent)) || seen ? enemyPower() : say("get " + name(quad ? "quad" : "pent"));
    }
    if (c == "tp_msgquaddead") return quadNear ? enemyPower() : say(name("quad") + " dead/over");
    if (c == "tp_msgtook") {
        if (now_ - tookAt_ > qw::numberOf(cvar_("tp_tooktimeout").value_or("15").c_str())) return none;
        if (!(tookFlag_ & (kQuad | kPent | kRing))) return say(powerup + "took " + took_ + " $[{%Y}$]");
        if (dead) return say(name("quad") + " dead/over");
        return say(power ? std::string("{&c0b0team&cfff} $tp_powerups") + (wants ? " need %u" : "") + " $[{%Y}$]" : "need %u $[{%Y}$]");
    }
    if (c == "tp_msgpoint") {
        if (!pointFlag_) return none;
        if (quadNear || pentNear || (pointFlag_ & kEyes)) return enemyPower();
        return say((pointFlag_ & kTeammate ? "{&c0b0" + point_ + "&cfff}" : point_) + " at $[{%y}$]");
    }
    if (c == "tp_msgsafe") {
        if (dead || (pointFlag_ & kEnemy)) return dead || !(quadNear || pentNear) ? none : enemyPower();
        const bool armor = items & (kItGa | kItYa | kItRa);
        return say("{&c0b0safe&cfff} {&c0b0[&cfff}{%l}{&c0b0]&cfff} " + std::string(armor ? "$colored_armor" : "") + (armor && (rl || lg) ? name("separator") : "") + (rl && lg ? name("rlg") : rl || lg ? "$bestweapon" : ""));
    }
    const std::string mate = pointFlag_ & kTeammate ? "{&c0b0" + point_ + "&cfff} " : "";
    if (c == "tp_msgkillme") {
        if (dead) return none;
        std::string s = mate + "{&cb1akill me [&cfff}{%l}{&cf2a]&cfff} " + (held == 7 ? name("rl") + ":$rockets " : held == 8 ? name("lg") + ":$cells " : "");
        if (held != 7 && stats_[kStatRockets] > 0) s += "{&cf13r&cfff}:$rockets ";
        if (held != 8 && stats_[kStatCells] > 0) s += "{&c2aac&cfff}:$cells";
        return say(s);
    }
    if (c == "tp_msgutake") return say(mate + (mate.empty() ? "you " : "") + "take" + here);
    return std::nullopt;
}

}  // namespace qw

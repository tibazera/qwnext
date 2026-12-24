#include "client/arsenal.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <fstream>
#include <sstream>

#include "demo/qwd.h"  // utf8Path

namespace qw {

const std::vector<WeaponSet>& weapons() {
    static const std::vector<WeaponSet> w = {{"axe", "Machado", {"v_axe"}},
                                          {"sg", "Espingarda", {"v_shot"}},
                                          {"ssg", "Espingarda dupla", {"v_shot2", "g_shot"}},
                                          {"ng", "Pregadora", {"v_nail", "g_nail", "spike"}},
                                          {"sng", "Super pregadora", {"v_nail2", "g_nail2", "s_spike"}},
                                          {"gl", "Lança-granadas", {"v_rock", "g_rock", "grenade"}},
                                          {"rl", "Lança-foguetes", {"v_rock2", "g_rock2", "missile"}},
                                          {"lg", "Raio", {"v_light", "g_light"}}};
    return w;
}

std::string weaponOf(const std::string& model) {
    const size_t slash = model.find_last_of('/') + 1;
    const std::string stem = model.substr(slash, model.find_last_of('.') - slash);
    for (const WeaponSet& w : weapons())
        if (std::find(w.models.begin(), w.models.end(), stem) != w.models.end()) return w.id;
    return {};
}

bool skinId(const std::string& s) {
    return !s.empty() && s.size() <= 24 && s.find_first_not_of("abcdefghijklmnopqrstuvwxyz0123456789_-") == std::string::npos;
}

WeaponSkin parseSkin(const std::string& weapon, const std::string& id, const std::string& text) {
    WeaponSkin s{weapon, id, id, "", 0};
    std::istringstream in(text);
    for (std::string line; std::getline(in, line);) {
        const size_t sp = line.find(' ');
        if (sp == std::string::npos) continue;
        std::string value = line.substr(sp + 1, 40);
        std::erase_if(value, [](char c) { return static_cast<unsigned char>(c) < ' '; });
        const std::string key = line.substr(0, sp);
        if (value.empty()) continue;
        if (key == "name") s.name = value;
        else if (key == "author") s.author = value;
        else if (key == "frags") s.frags = static_cast<int>(std::clamp(std::strtol(value.c_str(), nullptr, 10), 0L, 1000000L));
    }
    return s;
}

std::vector<WeaponSkin> findSkins(const Vfs& vfs) {
    std::vector<WeaponSkin> out;
    for (const WeaponSet& w : weapons()) {
        const std::string dir = std::string("arsenal/") + w.id;
        const size_t first = out.size();
        for (const std::string& id : vfs.folders(dir))
            if (skinId(id))
                if (const auto b = vfs.read(dir + "/" + id + "/skin.txt")) out.push_back(parseSkin(w.id, id, std::string(b->begin(), b->end())));
        std::sort(out.begin() + static_cast<std::ptrdiff_t>(first), out.end(),
                  [](const WeaponSkin& a, const WeaponSkin& b) { return a.frags != b.frags ? a.frags < b.frags : a.id < b.id; });
    }
    return out;
}

namespace {
struct Box {
    float lo[3], hi[3];
    float size(int k) const { return hi[k] - lo[k]; }
    float mid(int k) const { return (hi[k] + lo[k]) / 2; }
    float most() const { return std::max({size(0), size(1), size(2), 0.01f}); }
};
Box boxOf(const MdlModel& m, uint32_t pose) {
    Box b{{1e9f, 1e9f, 1e9f}, {-1e9f, -1e9f, -1e9f}};
    for (size_t i = 0; i < m.vertsPerPose; i++)
        for (int k = 0; k < 3; k++) {
            const float v = m.poses[size_t{pose} * m.vertsPerPose + i].pos[k];
            b.lo[k] = std::min(b.lo[k], v);
            b.hi[k] = std::max(b.hi[k], v);
        }
    return b;
}
}  // namespace

bool fitModel(const MdlModel& original, MdlModel& m) {
    const size_t frames = original.frameNumPoses.size();
    if (!original.vertsPerPose || !m.vertsPerPose || (m.frameNumPoses.size() != frames && m.frameNumPoses.size() != 1)) return false;
    const Box want = boxOf(original, original.frameFirstPose[0]), have = boxOf(m, m.frameFirstPose[0]);
    float scale = have.most() / want.most();
    scale = scale > 1.25f || scale < 0.8f ? 1 / scale : 1;
    for (int k = 0; k < 3; k++) {  // nor much fatter: a skin never hides the view or makes a rocket easier to see
        const float room = 1.5f * std::max(want.size(k), 0.25f * want.most());
        if (have.size(k) * scale > room) scale = room / have.size(k);
    }
    float move[3];
    for (int k = 0; k < 3; k++) {
        const float off = want.mid(k) - have.mid(k) * scale;
        move[k] = scale != 1 || std::fabs(off) > 0.15f * want.most() ? off : 0;
    }
    for (MdlVertex& v : m.poses)
        for (int k = 0; k < 3; k++) v.pos[k] = v.pos[k] * scale + move[k];
    if (m.frameNumPoses.size() == frames) return true;
    // One frame for a model that moves (recoil, a swing): it slides as the middle of the original does.
    // ponytail: no turning, so a still axe only shifts; give it the original's frames for a real swing.
    if (size_t{m.vertsPerPose} * frames > size_t{1} << 24) return false;
    auto middle = [&](size_t f, int k) {
        double sum = 0;
        for (size_t i = 0; i < original.vertsPerPose; i++) sum += original.poses[size_t{original.frameFirstPose[f]} * original.vertsPerPose + i].pos[k];
        return static_cast<float>(sum / original.vertsPerPose);
    };
    const std::vector<MdlVertex> still(m.poses.begin(), m.poses.begin() + m.vertsPerPose);
    m.poses.clear();
    m.frameFirstPose.clear();
    m.frameNumPoses.assign(frames, 1);
    m.frameTimes.assign(frames, {});
    for (size_t f = 0; f < frames; f++) {
        m.frameFirstPose.push_back(static_cast<uint32_t>(f));
        const float by[3] = {middle(f, 0) - middle(0, 0), middle(f, 1) - middle(0, 1), middle(f, 2) - middle(0, 2)};
        for (MdlVertex v : still) {
            for (int k = 0; k < 3; k++) v.pos[k] += by[k];
            m.poses.push_back(v);
        }
    }
    return true;
}

std::string killWeapon(const std::string& line, const std::string& me) {
    static constexpr struct { const char *before, *after, *weapon; } kDeaths[] = {
        {" was ax-murdered by ", "", "axe"}, {" was axed to pieces by ", "!", "axe"},
        {" chewed on ", "'s boomstick", "sg"}, {" was lead poisoned by ", "", "sg"},
        {" ate 2 loads of ", "'s buckshot", "ssg"}, {" ate 8 loads of ", "'s buckshot", "ssg"},
        {" was nailed by ", "", "ng"}, {" was body pierced by ", "", "ng"},
        {" was punctured by ", "", "sng"}, {" was perforated by ", "", "sng"}, {" was ventilated by ", "", "sng"}, {" was straw-cuttered by ", "", "sng"},
        {" eats ", "'s pineapple", "gl"}, {" was gibbed by ", "'s grenade", "gl"},
        {" rides ", "'s rocket", "rl"}, {" was gibbed by ", "'s rocket", "rl"}, {" was brutalized by ", "'s quad rocket", "rl"}, {" was smeared by ", "'s quad rocket", "rl"},
        {" accepts ", "'s shaft", "lg"}, {" accepts ", "'s discharge", "lg"}, {" drains ", "'s batteries", "lg"}, {" gets a natural disaster from ", "", "lg"}};
    if (me.empty() || line.find(": ") != std::string::npos) return {};  // chat
    for (const auto& d : kDeaths) {
        const std::string end = d.before + me + d.after;
        if (line.size() > end.size() && line.ends_with(end)) return d.weapon;
    }
    return line.starts_with(me + " rips ") && line.ends_with(" a new one") ? "rl" : "";
}

std::map<std::string, int> loadFrags(const std::string& path) {
    std::map<std::string, int> out;
    std::ifstream f(utf8Path(path));
    std::string weapon;
    for (int n; f >> weapon >> n;)
        for (const WeaponSet& w : weapons())
            if (weapon == w.id && n > 0) out[weapon] = n;
    return out;
}

bool saveFrags(const std::string& path, const std::map<std::string, int>& frags) {
    const auto to = utf8Path(path), part = utf8Path(path + ".tmp");
    {
        std::ofstream f(part);
        for (const auto& [w, n] : frags) f << w << ' ' << n << '\n';
        if (!f.flush()) return false;
    }
    std::error_code ec;
    std::filesystem::rename(part, to, ec);
    return !ec;
}

const std::vector<std::string>& rulesetNames() {
    static const std::vector<std::string> n = {"default", "smackdown", "smackdrive", "thunderdome", "qcon", "mtfl"};
    return n;
}

Ruleset rulesetOf(const std::string& name) {  // ezQuake src/rulesets.c
    const bool smack = name == "smackdown" || name == "smackdrive", qcon = name == "qcon";
    return {smack || qcon, smack || qcon, qcon, name == "mtfl"};
}

}  // namespace qw

#include "client/arsenal.h"

#include <algorithm>
#include <cmath>
#include <cstdlib>
#include <fstream>
#include <sstream>

#include "demo/qwd.h"  // utf8Path

namespace qw {

const std::vector<WeaponSet>& weapons() {
    static const std::vector<WeaponSet> w = {{"axe", "Axe", {"v_axe"}},
                                          {"sg", "Shotgun", {"v_shot"}},
                                          {"ssg", "Super shotgun", {"v_shot2", "g_shot"}},
                                          {"ng", "Nailgun", {"v_nail", "g_nail", "spike"}},
                                          {"sng", "Super nailgun", {"v_nail2", "g_nail2", "s_spike"}},
                                          {"gl", "Grenade launcher", {"v_rock", "g_rock", "grenade"}},
                                          {"rl", "Rocket launcher", {"v_rock2", "g_rock2", "missile"}},
                                          {"lg", "Lightning gun", {"v_light", "g_light"}}};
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

int levelFrags(int level) { return 25 * level * (level - 1); }
int playerLevel(int frags) {
    int level = 1;
    while (level < 100 && frags >= levelFrags(level + 1)) level++;
    return level;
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
        else if (key == "level") s.frags = levelFrags(static_cast<int>(std::clamp(std::strtol(value.c_str(), nullptr, 10), 1L, 100L)));
    }
    return s;
}

std::vector<WeaponSkin> findSkins(const Vfs& vfs) {
    std::vector<WeaponSkin> out;
    for (const WeaponSet& w : weapons()) {
        const std::string dir = std::string("arsenal/") + w.id;
        const size_t first = out.size();
        for (const std::string& id : vfs.folders(dir))
            if (skinId(id) && id != "moderno-ouro")  // Modern Gold is retired; the art packs still carry it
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
    // A skin made for this place stays as it is: Quake's guns go on behind the eye, where a skin has no need to.
    bool made = scale > 0.4f;
    for (int k = 0; k < 3; k++) made &= have.lo[k] > want.lo[k] - 0.05f * want.most() && have.hi[k] < want.hi[k] + 0.05f * want.most();
    scale = !made && (scale > 1.25f || scale < 0.8f) ? 1 / scale : 1;
    for (int k = 0; k < 3; k++) {  // nor much fatter: a skin never hides the view or makes a rocket easier to see
        if (made) break;
        const float room = 1.5f * std::max(want.size(k), 0.25f * want.most());
        if (have.size(k) * scale > room) scale = room / have.size(k);
    }
    float move[3];
    for (int k = 0; k < 3; k++) {
        const float off = want.mid(k) - have.mid(k) * scale;
        move[k] = made ? 0 : scale != 1 || std::fabs(off) > 0.15f * want.most() ? off : 0;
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

std::map<std::string, int> loadFrags(const std::string& path) {
    std::map<std::string, int> out;
    std::ifstream f(utf8Path(path));
    std::string weapon;
    for (int n; f >> weapon >> n;)
        for (const WeaponSet& w : weapons())
            if (weapon == w.id && n > 0) out[weapon] = n;
    return out;
}

int fragsFor(const std::map<std::string, int>& frags, const std::string& weapon) {
    if (weapon != "player") return frags.contains(weapon) ? frags.at(weapon) : 0;
    int64_t all = 0;
    for (const auto& [w, n] : frags) all += n;
    return static_cast<int>(std::min<int64_t>(all, 1000000000));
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
    return {smack || qcon, smack || qcon, qcon, name == "mtfl", smack || qcon || name == "thunderdome", qcon};
}

}  // namespace qw

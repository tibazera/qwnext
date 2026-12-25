#include "demo/item_clock.h"

#include <algorithm>
#include <cstdio>

#include "proto/svc.h"

namespace qw {

const ItemKind kItemKinds[13] = {  // mvd_wp_info
    {"ssg", "&cf0fssg&r", "#ff8cff", 2, nullptr, 0, false}, {"ng", "&cf0fng&r", "#ff8cff", 4, nullptr, 0, false},
    {"sng", "&cf0fsng&r", "#ff8cff", 8, nullptr, 0, false}, {"gl", "&cf0fgl&r", "#ff8cff", 16, nullptr, 0, false},
    {"rl", "&cf0frl&r", "#ff8cff", 32, "progs/g_rock2.mdl", 0, true}, {"lg", "&cf0flg&r", "#ff8cff", 64, "progs/g_light.mdl", 0, true},
    {"ring", "&cff0ring&r", "#ffee44", 524288, "progs/invisibl.mdl", 0, false}, {"quad", "&c00fquad&r", "#6c9cff", 4194304, "progs/quaddama.mdl", 0, false},
    {"pent", "&cf00pent&r", "#ff6a5c", 1048576, "progs/invulner.mdl", 0, false}, {"ga", "&c0f0ga&r", "#6cf07c", 8192, "progs/armor.mdl", 0, false},
    {"ya", "&cff0ya&r", "#ffee44", 16384, "progs/armor.mdl", 1, false}, {"ra", "&cf00ra&r", "#ff6a5c", 32768, "progs/armor.mdl", 2, false},
    {"mh", "&c00fmh&r", "#6c9cff", 65536, "maps/b_bh100.bsp", 0, false}};

bool ItemClock::read(const std::string& line, const SvcParser& ps, double now) {
    char what[8] = "";
    int entity = 0, a = 0, b = 0;
    const int n = std::sscanf(line.c_str(), "//ktx %7s %d %d %d", what, &entity, &a, &b) - 1;
    const std::string word = what;
    if (word == "matchstart") { entries_.clear(); return true; }
    if (n < 1 || entity < 1) return false;
    const auto old = std::find_if(entries_.begin(), entries_.end(), [&](const Entry& e) { return e.entity == entity; });
    const auto took = [&](int kind, int player, bool pack, const float* at) {
        if (player < 1 || player > kMaxClients) return;
        Taken t{kind, player - 1, pack, now, {at[0], at[1], at[2]}};
        taken.push_back(t);
        if (taken.size() > 32) taken.pop_front();
        ++takenCount;
    };
    if (word == "expire" || (word == "bp" && n >= 2)) {
        if (old == entries_.end() || !old->pack) return true;
        if (word == "bp") took(old->kind, a, true, ps.playerStates[static_cast<size_t>(std::clamp(a, 1, kMaxClients) - 1)].origin);
        entries_.erase(old);
        return true;
    }
    if (word == "drop" && n >= 3) {  // A: the weapon in it
        if (old != entries_.end()) entries_.erase(old);
        for (int k = 0; k < 13; k++)
            if (kItemKinds[k].bit == a && b >= 1 && b <= kMaxClients) {
                Entry e{k, entity, now + 120, true, b - 1};
                std::copy_n(ps.playerStates[static_cast<size_t>(b - 1)].origin, 3, e.at);
                entries_.push_back(e);
            }
        return true;
    }
    if (!(word == "took" && n >= 3) && !(word == "timer" && n >= 2)) return false;
    int model = 0, skin = 0;
    const float* at = nullptr;
    if (const auto i = static_cast<size_t>(entity); i < ps.baselines.size() && ps.baselines[i].modelindex) model = ps.baselines[i].modelindex, skin = ps.baselines[i].skinnum, at = ps.baselines[i].origin;
    else if (i < ps.rdBaselines.size()) model = ps.rdBaselines[i].modelindex, skin = ps.rdBaselines[i].skinnum, at = ps.rdBaselines[i].origin;
    if (!at || model < 1 || static_cast<size_t>(model) >= ps.models.size()) return true;
    const auto dm = ps.serverinfo.find("deathmatch");
    for (int k = 0; k < 13; k++) {
        const ItemKind& kind = kItemKinds[k];
        if (!kind.model || ps.models[static_cast<size_t>(model)] != kind.model || skin != kind.skin || (kind.dm1 && (dm == ps.serverinfo.end() || dm->second != "1"))) continue;
        if (word == "took") took(k, b, false, at);
        if (old != entries_.end()) entries_.erase(old);
        if (a > 0) {  // 0: a mega health, which counts from when it wears off ("timer")
            Entry e{k, entity, now + a, false, -1};
            std::copy_n(at, 3, e.at);
            entries_.push_back(e);
        }
        break;
    }
    return true;
}

std::vector<ItemClock::Entry> ItemClock::due(double now, double limit) const {
    std::vector<Entry> out;
    for (const Entry& e : entries_)
        if (e.due > now - 1 && (e.pack || e.due - now < limit)) out.push_back(e);
    std::stable_sort(out.begin(), out.end(), [](const Entry& a, const Entry& b) { return a.due < b.due; });
    return out;
}

}  // namespace qw

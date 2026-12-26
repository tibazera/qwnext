#include "client/director.h"

#include <algorithm>

#include "client/scene.h"

namespace qw {

void Director::rate(double now, const std::vector<Watched>& players) {
    if (now < last_) reset();  // a demo that went back
    last_ = now;
    for (const Watched& w : players) {
        if (w.slot < 0 || w.slot >= kMaxClients) continue;
        Past& p = past_[static_cast<size_t>(w.slot)];
        const int stack = std::max(w.health, 0) + w.armor;
        if (p.known && stack < p.stack) {
            p.damage = (now - p.hurt < 2 ? p.damage : 0) + p.stack - stack;
            p.hurt = now;
        }
        if (p.known && w.frags > p.frags) {
            p.kills = (now - p.scored < 5 ? p.kills : 0) + w.frags - p.frags;
            p.scored = now;
        }
        p.known = true;
        p.stack = stack;
        p.frags = w.frags;
        double score = std::min(stack, 300);
        if (w.items & (32 | 64)) score += 80;   // rocket or lightning
        if (w.items & 4194304) score += 200;    // quad
        if (w.items & 1048576) score += 200;    // pentagram
        if (now - p.hurt < 2) score += std::min(p.damage, 150);
        if (now - p.scored < 5) score += 60 * std::min(p.kills, 4);
        if (w.health == -1000) score += 1;       // nothing known: only the frags tell
        else if (w.health <= 0) score = 0;
        score_[static_cast<size_t>(w.slot)] = score;
    }
}

int Director::pick(double now, int current, const std::vector<Watched>& players) {
    rate(now, players);
    int best = -1;
    double top = 0, mine = -1;
    for (const Watched& w : players) {
        if (w.slot < 0 || w.slot >= kMaxClients) continue;
        const double score = score_[static_cast<size_t>(w.slot)];
        if (w.slot == current) mine = score;
        if (score > top || best < 0) { top = score; best = w.slot; }
    }
    if (best < 0 || best == current) return current;
    if (mine > 0 && (now - cut_ < 4 || top < mine * 1.25 + 20)) return current;
    if (mine == 0 && now - cut_ < 1.5) return current;  // the death is worth seeing
    cut_ = now;
    return best;
}

void Director::spread(double now, std::vector<int>& views, const std::vector<Watched>& players) {
    rate(now, players);
    for (size_t v = 0; v < views.size() && v < cuts_.size(); v++) {
        const auto cur = std::find_if(players.begin(), players.end(), [&](const Watched& w) { return w.slot == views[v]; });
        if (cur == players.end() || now - cuts_[v] < 4) continue;
        double top = score_[static_cast<size_t>(cur->slot)] + 100;  // it stays unless another is clearly better
        const int was = views[v];
        for (const Watched& w : players)
            if (w.slot >= 0 && w.slot < kMaxClients && w.team == cur->team && std::find(views.begin(), views.end(), w.slot) == views.end() && score_[static_cast<size_t>(w.slot)] > top)
                top = score_[static_cast<size_t>(w.slot)], views[v] = w.slot;
        if (views[v] != was) cuts_[v] = now;
    }
}

int Director::layout(double now, const std::vector<Watched>& players) {
    rate(now, players);
    if (now - laidOut_ < 8) return views_;
    double top = 0, second = 0;
    int busy = 0;
    for (const Watched& w : players) {
        if (w.slot < 0 || w.slot >= kMaxClients) continue;
        const auto at = static_cast<size_t>(w.slot);
        if (score_[at] > top) second = top, top = score_[at];
        else second = std::max(second, score_[at]);
        busy += now - past_[at].hurt < 2 || now - past_[at].scored < 5;
    }
    const int want = top - second >= 300 ? 1 : busy >= 4 ? 4 : busy >= 2 ? 2 : 1;
    if (want != views_) laidOut_ = now, views_ = want;
    return views_;
}

void pickViews(const SvcParser& p, int tracked, size_t others, std::vector<int>& views, int& before) {
    if (!others || tracked < 0) { views.clear(); return; }
    const auto has = [&](int k) { return std::find(views.begin(), views.end(), k) != views.end(); };
    if (const auto at = std::find(views.begin(), views.end(), tracked); at != views.end()) {
        if (before >= 0 && !has(before)) *at = before;  // the two change places
        else views.erase(at);
    }
    before = tracked;
    std::erase_if(views, [&](int k) { return !playerCurrent(p, k); });
    if (views.size() > others) views.resize(others);
    const auto teamOf = [&](int k) { return infoStr(p.players[static_cast<size_t>(k)].userinfo, "team"); };
    while (views.size() < others) {
        int best = -1, bestSeen = 0;
        for (int k = 0; k < kMaxClients; k++) {
            if (k == tracked || !playerCurrent(p, k) || has(k)) continue;
            const int seen = (teamOf(k) == teamOf(tracked)) + static_cast<int>(std::count_if(views.begin(), views.end(), [&](int o) { return teamOf(o) == teamOf(k); }));
            if (best < 0 || seen < bestSeen || (seen == bestSeen && p.players[static_cast<size_t>(k)].frags > p.players[static_cast<size_t>(best)].frags)) best = k, bestSeen = seen;
        }
        if (best < 0) break;
        views.push_back(best);
    }
}

}  // namespace qw

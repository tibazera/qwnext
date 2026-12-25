#include "client/director.h"

#include <algorithm>

namespace qw {

int Director::pick(double now, int current, const std::vector<Watched>& players) {
    if (now < last_) reset();  // a demo that went back
    last_ = now;
    int best = -1;
    double top = 0, mine = -1;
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
        if (w.slot == current) mine = score;
        if (score > top || best < 0) { top = score; best = w.slot; }
    }
    if (best < 0 || best == current) return current;
    if (mine > 0 && (now - cut_ < 4 || top < mine * 1.25 + 20)) return current;
    if (mine == 0 && now - cut_ < 1.5) return current;  // the death is worth seeing
    cut_ = now;
    return best;
}

}  // namespace qw

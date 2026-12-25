// What KTX writes in a demo about its items ("//ktx took", "timer", "drop", "bp", "expire"): when each comes back, who took it.
#pragma once
#include <cstdint>
#include <deque>
#include <string>
#include <vector>

namespace qw {

class SvcParser;

struct ItemKind {
    const char* key;     // hud_itemsclock_filter, and tp_name_KEY
    const char* name;    // with ezQuake's colours
    const char* css;     // the same colour for the frag list
    int bit;             // IT_*
    const char* model;   // nullptr: only known from a backpack
    int skin;
    bool dm1;            // comes back in deathmatch 1 only
};
extern const ItemKind kItemKinds[13];

class ItemClock {
public:
    struct Entry {
        int kind = 0, entity = 0;
        double due = 0;     // demo time: the item is there again, or the backpack goes
        bool pack = false;
        int from = -1;      // player slot that dropped the backpack
        float at[3] = {0, 0, 0};
    };
    struct Taken {
        int kind = 0, player = 0;  // slot
        bool pack = false;
        double when = 0;
        float at[3] = {0, 0, 0};
    };
    // False if LINE is not one of them.
    bool read(const std::string& line, const SvcParser& ps, double now);
    void clear() { entries_.clear(); }
    std::vector<Entry> due(double now, double limit) const;  // the soonest first; one that came back stays for a second
    std::deque<Taken> taken;  // the newest 32
    uint64_t takenCount = 0;

private:
    std::vector<Entry> entries_;
};

}  // namespace qw

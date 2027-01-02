#include "client/hudedit.h"

#include <algorithm>
#include <array>
#include <cmath>
#include <cstdio>
#include <set>
#include <utility>

#include "client/number.h"

namespace qw {

const std::vector<HudPiece>& hudPieces() {
    static const std::vector<HudPiece> all = [] {
        std::vector<HudPiece> p = {
            {"health", "Health", "How much health you have.", "You", {"health"}, 4},
            {"bar_health", "Health bar", "Your health as a bar that empties.", "You", {"bar_health"}},
            {"healthdamage", "Damage to your health", "The size of the last hit, for a moment.", "You", {"healthdamage"}, 4},
            {"armor", "Armor", "How much armor you have.", "You", {"armor"}, 4},
            {"iarmor", "Armor picture", "Green, yellow or red armor.", "You", {"iarmor"}, 3},
            {"bar_armor", "Armor bar", "Your armor as a bar that empties.", "You", {"bar_armor"}},
            {"armordamage", "Damage to your armor", "What the last hit took from the armor.", "You", {"armordamage"}, 4},
            {"face", "Player's face", "The face of Quake's bar: it bleeds as you do.", "You", {"face"}},
            {"speed", "Speed", "How fast you move.", "You", {"speed"}},
            {"keys", "Keys you press", "Forward, back, sides, jump and fire, lit as you press.", "You", {"keys"}},
            {"weapons", "Weapons you have", "All the weapons, with the one in hand marked.", "Weapons", {"gun2", "gun3", "gun4", "gun5", "gun6", "gun7", "gun8"}, 5},
            {"gun", "Weapon in hand", "Only the one you are using.", "Weapons", {"gun"}, 5},
            {"ammo", "Ammo of the weapon in hand", "The large number.", "Weapons", {"ammo"}, 4},
            {"iammo", "Ammo picture", "Shells, nails, rockets or cells.", "Weapons", {"iammo"}, 3},
            {"ammos", "All the ammo", "Shells, nails, rockets and cells: four numbers.", "Weapons", {"ammo1", "ammo2", "ammo3", "ammo4"}, 4},
            {"iammos", "Pictures of all the ammo", "To go beside the four numbers.", "Weapons", {"iammo1", "iammo2", "iammo3", "iammo4"}, 3},
            {"weaponstats", "Accuracy of your weapons", "How many of your shots hit.", "Weapons", {"weaponstats"}},
            {"powers", "Quad, pent, ring and suit", "Shows while you have one.", "Items", {"ring", "pent", "suit", "quad"}, 3},
            {"cards", "Gold and silver keys", "The keys that open doors in the map.", "Items", {"key1", "key2"}, 3},
            {"sigils", "Runes", "The four runes of the campaign, or of the CTF.", "Items", {"sigil1", "sigil2", "sigil3", "sigil4"}, 3},
            {"itemsclock", "When items come back", "Seconds left for quad, armors and the rest. Demos and broadcasts only.", "Items", {"itemsclock"}},
            {"gameclock", "Match time", "The clock of the match.", "Match", {"gameclock"}, 4},
            {"teamfrags", "Score of each team", "One line for each team.", "Match", {"teamfrags"}},
            {"frags", "Frags of each player", "One box for each player.", "Match", {"frags"}},
            {"score_bar", "Score of the two sides", "Both names and both scores in one line.", "Match", {"score_bar"}},
            {"score_team", "Score: yours", "Only the number of your side.", "Match", {"score_team"}, 4},
            {"score_enemy", "Score: the enemy's", "Only the number of the other side.", "Match", {"score_enemy"}, 4},
            {"score_difference", "Score: how far ahead", "Your score less theirs.", "Match", {"score_difference"}, 4},
            {"score_position", "Your place in the match", "First, second, third...", "Match", {"score_position"}, 4},
            {"teaminfo", "Your teammates", "Health, armor, weapon and place of each one.", "Match", {"teaminfo"}},
            {"teamholdbar", "Control of the map (bar)", "How much of the map each team holds. Demos and broadcasts only.", "Match", {"teamholdbar"}},
            {"teamholdinfo", "Control of the map (items)", "Which team holds each armor and weapon. Demos and broadcasts only.", "Match", {"teamholdinfo"}},
            {"radar", "Small map", "The map from above with the players. Demos and broadcasts only.", "Match", {"radar"}},
            {"tracking", "Name of who you watch", "When you are a spectator or in a demo.", "Match", {"tracking"}},
            {"mapvote", "Vote for a map", "Somebody asked to change the map.", "Match", {"mapvote"}},
            {"ownfrags", "You fragged...", "The name of who you just killed.", "Messages", {"ownfrags"}},
            {"tracker", "Who killed who", "The list of the last kills.", "Messages", {"tracker"}},
            {"notify", "Chat", "What players and the server write.", "Messages", {"notify"}},
            {"centerprint", "Large message of the server", "The countdown and the warnings, in the middle.", "Messages", {"centerprint"}},
            {"static_text", "A text of yours", "Anything you want written on the screen.", "Messages", {"static_text"}},
            {"fps", "FPS", "Frames per second.", "Computer", {"fps"}, 4},
            {"frametime", "Frame time", "Milliseconds of the slowest frame.", "Computer", {"frametime"}, 4},
            {"ping", "Ping", "Your delay to the server.", "Computer", {"ping"}, 4},
            {"net", "Connection numbers", "Ping, loss and traffic, in detail.", "Computer", {"net"}},
            {"netproblem", "Connection warning", "Shows when the server stops answering.", "Computer", {"netproblem"}},
            {"clock", "Time of day", "The clock of your computer.", "Computer", {"clock"}, 4},
            {"democlock", "Time of the demo", "How far into the demo you are.", "Computer", {"democlock"}, 4},
            {"scoreclock", "Date and time on the scoreboard", "Shows with the scoreboard only.", "Computer", {"scoreclock"}}};
        for (int k = 1; k <= 9; k++) p.push_back({"group" + std::to_string(k), "Empty box " + std::to_string(k), "A plain box to put behind other pieces.", "Boxes for the background", {"group" + std::to_string(k)}});
        return p;
    }();
    return all;
}

static const HudPiece* piece(const std::string& id) {
    const auto& all = hudPieces();
    const auto it = std::find_if(all.begin(), all.end(), [&](const HudPiece& p) { return p.id == id; });
    return it == all.end() ? nullptr : &*it;
}
static std::string tidy(double v) {
    char b[32];
    std::snprintf(b, sizeof b, "%.2f", v);
    std::string s = b;
    while (s.back() == '0') s.pop_back();
    if (s.back() == '.') s.pop_back();
    return s == "-0" ? "0" : s;
}
static std::string name(const std::string& e, const char* key) { return "hud_" + e + "_" + key; }
static bool contains(const std::vector<std::string>& v, const std::string& s) { return std::find(v.begin(), v.end(), s) != v.end(); }
static std::string parentOf(const EzHud& hud, const std::string& e) {  // "" = an area of the screen
    std::string p = hud.value(e, "place");
    if (!p.empty() && p[0] == '@') p.erase(0, 1);
    return hud.value(p, "show").empty() ? "" : p;
}
static bool visible(const EzHud& hud, const std::string& e) { return hud.shown(e) && hud.value(e, "draw") != "0"; }
static HudBox around(const HudBox& a, const HudBox& b) {
    if (!a.w) return b;
    if (!b.w) return a;
    const int x = std::min(a.x, b.x), y = std::min(a.y, b.y);
    return {a.name, x, y, std::max(a.x + a.w, b.x + b.w) - x, std::max(a.y + a.h, b.y + b.h) - y};
}

HudBox HudEdit::box(const EzHud& hud, const std::string& id) {
    HudBox all;
    if (const HudPiece* p = piece(id))
        for (const std::string& e : p->elements)
            if (const HudBox* b = hud.box(e); b && visible(hud, e)) all = around(all, *b);
    all.name = id;
    return all;
}
HudBox HudEdit::box(const EzHud& hud) const {
    HudBox all;
    for (const std::string& id : selected) all = around(all, box(hud, id));
    return all;
}
bool HudEdit::shown(const EzHud& hud, const std::string& id) {
    const HudPiece* p = piece(id);
    return p && std::any_of(p->elements.begin(), p->elements.end(), [&](const std::string& e) { return visible(hud, e); }) && box(hud, id).w > 0;
}
bool HudEdit::has(const std::string& id) const { return contains(selected, id); }
std::vector<std::string> HudEdit::elements() const {
    std::vector<std::string> out;
    for (const std::string& id : selected)
        if (const HudPiece* p = piece(id)) out.insert(out.end(), p->elements.begin(), p->elements.end());
    return out;
}

std::string HudEdit::at(const EzHud& hud, float x, float y) const {
    const HudBox* best = nullptr;  // the smallest: panels are under what is on them
    for (const HudBox& b : hud.boxes) {
        const float room = b.w < 8 || b.h < 8 ? 3.f : 0.f;
        if (b.w <= 0 || b.h <= 0 || !visible(hud, b.name) || x < static_cast<float>(b.x) - room || y < static_cast<float>(b.y) - room ||
            x >= static_cast<float>(b.x + b.w) + room || y >= static_cast<float>(b.y + b.h) + room) continue;
        if (!best || b.w * b.h <= best->w * best->h) best = &b;
    }
    std::string id;
    int size = 0;
    for (const HudPiece& p : hudPieces()) {
        if (best && contains(p.elements, best->name)) return p.id;
        if (best) continue;
        const HudBox b = box(hud, p.id);  // between two weapons: still on the weapons
        if (b.w && x >= static_cast<float>(b.x) && y >= static_cast<float>(b.y) && x < static_cast<float>(b.x + b.w) && y < static_cast<float>(b.y + b.h) && (id.empty() || b.w * b.h < size)) id = p.id, size = b.w * b.h;
    }
    return id;
}

int HudEdit::corner(const EzHud& hud, float x, float y, float reach) const {
    const HudBox b = box(hud);
    if (!b.w) return -1;
    for (int k = 0; k < 4; k++)
        if (std::abs(x - static_cast<float>(b.x + (k & 1 ? b.w : 0))) <= reach && std::abs(y - static_cast<float>(b.y + (k & 2 ? b.h : 0))) <= reach) return k;
    return -1;
}

void HudEdit::press(const EzHud& hud, float x, float y, bool add, float reach) {
    guideX.clear(), guideY.clear();
    went_ = false;
    fromX_ = x, fromY_ = y;
    before_ = add ? selected : std::vector<std::string>{};
    if (!add && corner(hud, x, y, reach) >= 0) act = Act::Size;
    else if (const std::string hit = at(hud, x, y); hit.empty()) {
        act = Act::Area;
        area = {"", static_cast<int>(x), static_cast<int>(y), 0, 0};
        selected = before_;
        return;
    } else {
        act = Act::Move;
        if (add && has(hit)) { std::erase(selected, hit); act = Act::None; return; }
        if (!add && !has(hit)) selected.clear();
        if (!has(hit)) selected.push_back(hit);
    }
    from_ = box(hud);
    start_.clear();
    for (const std::string& e : hud.names())
        for (const char* key : {"pos_x", "pos_y", "scale", "width", "height"}) start_[name(e, key)] = hud.value(e, key);
}

// Moves these and nothing else: what hangs on one of them and is not among them steps back as much. Only what lies on a
// panel goes along with it.
HudEdit::Changes HudEdit::moved(const EzHud& hud, const std::vector<std::string>& all, double dx, double dy, bool fromStart) const {
    Changes out;
    const auto step = [&](const std::string& e, double x, double y) {
        for (const auto& [key, by] : {std::pair{"pos_x", x}, std::pair{"pos_y", y}}) {
            const std::string was = fromStart ? start_.at(name(e, key)) : hud.value(e, key), to = tidy(numberOf(was.c_str()) + by);
            if (to != hud.value(e, key)) out.push_back({name(e, key), to});
        }
    };
    const auto carried = [&](const std::string& e) {  // some element above it moves, so it does too
        std::string p = parentOf(hud, e);
        for (int k = 0; k < 80 && !p.empty(); k++, p = parentOf(hud, p)) if (contains(all, p)) return p;
        return std::string();
    };
    for (const std::string& e : hud.names()) {
        const bool mine = contains(all, e);
        if (mine && carried(e).empty()) step(e, dx, dy);
        else if (!mine && contains(all, parentOf(hud, e)) && parentOf(hud, e).rfind("group", 0) != 0) step(e, -dx, -dy);
    }
    return out;
}

static std::vector<std::pair<float, float>> sides(int at, int size) {  // start, middle and end: the place and how far from the start
    const float a = static_cast<float>(at), s = static_cast<float>(size);
    return {{a, 0.f}, {a + s / 2, s / 2}, {a + s, s}};
}

HudEdit::Changes HudEdit::drag(const EzHud& hud, float x, float y, int w, int h, bool free) {
    if (act == Act::None) return {};
    if (act == Act::Area) {
        area = {"", static_cast<int>(std::min(x, fromX_)), static_cast<int>(std::min(y, fromY_)), static_cast<int>(std::abs(x - fromX_)), static_cast<int>(std::abs(y - fromY_))};
        selected = before_;
        for (const HudPiece& p : hudPieces()) {
            const HudBox b = box(hud, p.id);  // panels only when they are all inside: they are big and under the rest
            const bool whole = b.x >= area.x && b.y >= area.y && b.x + b.w <= area.x + area.w && b.y + b.h <= area.y + area.h;
            const bool some = b.x < area.x + area.w && b.y < area.y + area.h && b.x + b.w > area.x && b.y + b.h > area.y;
            if (b.w && (p.elements.front().rfind("group", 0) == 0 ? whole : some) && !has(p.id)) selected.push_back(p.id);
        }
        return {};
    }
    float dx = x - fromX_, dy = y - fromY_;
    if (!went_ && std::abs(dx) < 2 && std::abs(dy) < 2) return {};  // a click with a shaky hand
    went_ = true;
    if (act == Act::Size) {
        // The corner that stays: the one the piece is tied to.
        const std::vector<std::string> all = elements();
        const std::string first = all.empty() ? "" : all.front(), ax = hud.value(first, "align_x"), ay = hud.value(first, "align_y");
        const auto fixed = [](const std::string& a, int at, int size) { return static_cast<float>(at) + (a == "right" || a == "before" || a == "bottom" ? static_cast<float>(size) : a == "center" ? static_cast<float>(size) / 2 : 0.f); };
        const float cx = fixed(ax, from_.x, from_.w), cy = fixed(ay, from_.y, from_.h);
        const auto by = [](float now, float was, float mid, float size) {  // gripped on the side that stays: the other way round
            const float grip = was - mid;
            return std::abs(grip) < size / 4 ? std::max(0.1f, (size + (now - was) * (was < mid + size / 2 ? -1.f : 1.f)) / size) : std::max(0.1f, (now - mid) / grip);
        };
        const double sx = by(x, fromX_, cx, static_cast<float>(from_.w)), sy = by(y, fromY_, cy, static_cast<float>(from_.h));
        return scaled(hud, sx, sy, true);
    }
    guideX.clear(), guideY.clear();
    if (!free) {
        std::vector<float> xs = {0, 8, static_cast<float>(w) / 2, static_cast<float>(w - 8), static_cast<float>(w)}, ys = {0, 8, static_cast<float>(h) / 2, static_cast<float>(h - 8), static_cast<float>(h)};
        for (const HudPiece& p : hudPieces()) {
            const HudBox b = has(p.id) ? HudBox{} : box(hud, p.id);
            if (!b.w) continue;
            for (const auto& [v, off] : sides(b.x, b.w)) xs.push_back(v);
            for (const auto& [v, off] : sides(b.y, b.h)) ys.push_back(v);
        }
        const auto stick = [](int from, int size, float& d, const std::vector<float>& lines, std::vector<float>& guide) {
            float best = 3.01f, to = d, line = 0;
            for (const auto& [v, off] : sides(from, size))
                for (const float l : lines)
                    if (const float gap = std::abs(v + d - l); gap < best) best = gap, to = l - v, line = l;
            if (best <= 3) d = to, guide.push_back(line);
        };
        stick(from_.x, from_.w, dx, xs, guideX);
        stick(from_.y, from_.h, dy, ys, guideY);
    }
    return moved(hud, elements(), std::round(dx), std::round(dy), true);
}

// Ties to the screen whatever of ALL is tied to an area of it: to the side nearest to BY, so that it is still there on
// a wider screen. Nothing moves.
HudEdit::Changes HudEdit::anchored(const EzHud& hud, const std::vector<std::string>& all, const HudBox& by, int w, int h) const {
    Changes out;
    const auto third = [](int at, int size, int screen) { const int mid = at * 2 + size; return mid * 3 < screen * 2 ? 0 : mid * 3 > screen * 4 ? 2 : 1; };
    const int cx = third(by.x, by.w, w), cy = third(by.y, by.h, h);
    for (const std::string& e : all) {
        const HudBox* b = hud.box(e);
        if (!b) continue;
        out.push_back({name(e, "place"), "screen"});
        out.push_back({name(e, "align_x"), std::array{"left", "center", "right"}[static_cast<size_t>(cx)]});
        out.push_back({name(e, "align_y"), std::array{"top", "center", "bottom"}[static_cast<size_t>(cy)]});
        out.push_back({name(e, "pos_x"), std::to_string(b->x - std::array{0, (w - b->w) / 2, w - b->w}[static_cast<size_t>(cx)])});
        out.push_back({name(e, "pos_y"), std::to_string(b->y - std::array{0, (h - b->h) / 2, h - b->h}[static_cast<size_t>(cy)])});
    }
    return out;
}

HudEdit::Changes HudEdit::release(const EzHud& hud, int w, int h) {
    const Act was = std::exchange(act, Act::None);
    guideX.clear(), guideY.clear();
    if (was != Act::Move || !went_) return {};
    std::vector<std::string> roots;
    for (const std::string& e : elements()) if (parentOf(hud, e).empty()) roots.push_back(e);
    return anchored(hud, roots, box(hud), w, h);
}

HudEdit::Changes HudEdit::nudge(const EzHud& hud, int dx, int dy) const { return moved(hud, elements(), dx, dy, false); }

HudEdit::Changes HudEdit::scaled(const EzHud& hud, double x, double y, bool fromStart) const {
    Changes out;
    const auto was = [&](const std::string& e, const char* key) { return fromStart ? start_.at(name(e, key)) : hud.value(e, key); };
    for (const std::string& e : elements()) {
        if (const std::string s = was(e, "scale"); !s.empty()) {
            const double even = std::abs(x - 1) > std::abs(y - 1) ? x : y;
            const std::string to = tidy(std::clamp(std::round(numberOf(s.c_str()) * even * 20) / 20, 0.2, 10.0));
            if (to != hud.value(e, "scale")) out.push_back({name(e, "scale"), to});
            continue;
        }
        for (const auto& [key, by] : {std::pair{"width", x}, std::pair{"height", y}})
            if (const std::string s = was(e, key); !s.empty()) {
                const bool percent = s.ends_with('%');
                const std::string to = tidy(std::clamp(std::round(numberOf(s.c_str()) * by), 2.0, percent ? 100.0 : 2000.0)) + (percent ? "%" : "");
                if (to != hud.value(e, key)) out.push_back({name(e, key), to});
            }
    }
    return out;
}
HudEdit::Changes HudEdit::resize(const EzHud& hud, double by) const {
    Changes out = scaled(hud, by, by, false);
    if (out.empty() && !selected.empty()) out = scaled(hud, by > 1 ? 1.5 : 1 / 1.5, by > 1 ? 1.5 : 1 / 1.5, false);  // too small for the step
    return out;
}

HudEdit::Changes HudEdit::put(const EzHud& hud, int column, int row, int w, int h) const {
    const HudBox b = box(hud);
    if (!b.w) return {};
    const int margin = 8, x = column == 0 ? margin : column == 1 ? (w - b.w) / 2 : w - b.w - margin, y = row == 0 ? margin : row == 1 ? (h - b.h) / 2 : h - b.h - margin;
    return moved(hud, elements(), x - b.x, y - b.y, false);
}

HudEdit::Changes HudEdit::show(const EzHud& hud, const std::string& id, bool on, int w, int h) const {
    const HudPiece* p = piece(id);
    if (!p) return {};
    Changes out;
    if (!on) {
        std::vector<std::string> left;  // what hangs on it stays where it is, but not on it
        for (const std::string& e : hud.names())
            if (!contains(p->elements, e) && contains(p->elements, parentOf(hud, e)) && visible(hud, e)) left.push_back(e);
        for (const std::string& e : left)
            if (const HudBox* b = hud.box(e))
                for (auto& c : anchored(hud, {e}, *b, w, h)) out.push_back(std::move(c));
    }
    for (const std::string& e : p->elements) {
        out.push_back({name(e, "show"), on ? "1" : "0"});
        if (on && hud.value(e, "draw") == "0") out.push_back({name(e, "draw"), "1"});
        if (!on) continue;
        std::string up = parentOf(hud, e);
        bool lost = false;
        std::set<std::string> seen = {e};
        for (; !up.empty() && !contains(p->elements, up) && !lost; up = parentOf(hud, up)) lost = !hud.shown(up) || !seen.insert(up).second;
        if (lost) out.insert(out.end(), {{name(e, "place"), "screen"}, {name(e, "align_x"), "center"}, {name(e, "align_y"), "center"}, {name(e, "pos_x"), "0"}, {name(e, "pos_y"), "0"}});
    }
    return out;
}

static const std::vector<std::string> kBack = {"0", "0.25", "0.5", "0.75", "1"}, kRound = {"0", "4", "8", "16"}, kClear = {"1", "0.75", "0.5", "0.25"};
static std::pair<const char*, const std::vector<std::string>*> listOf(const std::string& what) {
    if (what == "back") return {"frame", &kBack};
    if (what == "round") return {"border_radius", &kRound};
    if (what == "clear") return {"item_opacity", &kClear};
    return {nullptr, nullptr};
}
static size_t nearest(const std::vector<std::string>& list, const std::string& v) {
    size_t best = 0;
    for (size_t k = 0; k < list.size(); k++)
        if (std::abs(numberOf(list[k].c_str()) - numberOf(v.c_str())) < std::abs(numberOf(list[best].c_str()) - numberOf(v.c_str()))) best = k;
    return best;
}

HudEdit::Changes HudEdit::cycle(const EzHud& hud, const std::string& what, int by) const {
    Changes out;
    std::string to;  // of the first one, for all of them
    for (const std::string& id : selected) {
        const HudPiece* p = piece(id);
        if (!p) continue;
        for (const std::string& e : p->elements) {
            if (what == "look") {
                if (p->looks < 2) continue;
                const int now = static_cast<int>(std::clamp(numberOf(hud.value(e, "style").c_str()), 0.0, p->looks - 1.0));
                out.push_back({name(e, "style"), std::to_string((now + by + p->looks) % p->looks)});
            } else if (const auto [key, list] = listOf(what); key) {
                if (to.empty()) to = (*list)[(nearest(*list, hud.value(e, key)) + list->size() + static_cast<size_t>(by + static_cast<int>(list->size()))) % list->size()];
                out.push_back({name(e, key), to});
            }
        }
    }
    return out;
}

std::string HudEdit::value(const EzHud& hud, const std::string& what) const {
    const HudPiece* p = selected.empty() ? nullptr : piece(selected.front());
    if (!p) return "";
    const std::string& e = p->elements.front();
    if (what == "look") return p->looks < 2 ? "" : std::to_string(static_cast<int>(std::clamp(numberOf(hud.value(e, "style").c_str()), 0.0, p->looks - 1.0)) + 1);
    if (what == "size") {
        const std::string s = hud.value(e, "scale");
        return s.empty() ? hud.value(e, "width") + " x " + hud.value(e, "height") : std::to_string(static_cast<int>(std::lround(numberOf(s.c_str()) * 100))) + "%";
    }
    const auto [key, list] = listOf(what);
    if (!key) return "";
    const double v = numberOf((*list)[nearest(*list, hud.value(e, key))].c_str());
    return what == "round" ? tidy(v) : std::to_string(static_cast<int>(std::lround(v * 100))) + "%";
}

HudEdit::Changes HudEdit::reset(const EzHud& hud) const {
    Changes out;  // how it looks, not where it is: that is what Undo is for
    for (const std::string& e : elements())
        for (const auto& [k, v] : hudDefaults())
            if (const std::string head = "hud_" + e + "_"; k.rfind(head, 0) == 0)
                if (const std::string key = k.substr(head.size()); key != "show" && key != "place" && key != "align_x" && key != "align_y" && key != "pos_x" && key != "pos_y" && hud.value(e, key) != v) out.push_back({k, v});
    return out;
}

}  // namespace qw

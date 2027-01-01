#include "client/gallery.h"
#include "client/number.h"

#include <algorithm>
#include <cmath>
#include <cstdio>
#include <cstdlib>

#include "proto/svc.h"

namespace qw {

namespace {
struct Item { const char *name, *english, *model; int skin = 0; };
struct Rack { const char *id, *name, *english; std::vector<Item> rows; };  // from the lowest row up
constexpr const char* kPlayerModel = "progs/player.mdl";
const std::string kBolt = "progs/bolt2.mdl";  // ours has no file: r_shaftlook
constexpr float kCell = 64, kLow = 40;        // of a row; the middle of the lowest one

const std::vector<Rack>& racks() {
    static const std::vector<Rack> all = {
        {"axe", "Machado", "Axe", {{"Machado", "Axe", "progs/v_axe.mdl"}}},
        {"sg", "Shotgun", "Shotgun", {{"Shotgun", "Shotgun", "progs/v_shot.mdl"}}},
        {"ssg", "Super shotgun", "Super shotgun", {{"Super shotgun no chão", "Super shotgun on the floor", "progs/g_shot.mdl"}, {"Super shotgun na mão", "Super shotgun in hand", "progs/v_shot2.mdl"}}},
        {"ng", "Nailgun", "Nailgun", {{"Nailgun no chão", "Nailgun on the floor", "progs/g_nail.mdl"}, {"Nailgun na mão", "Nailgun in hand", "progs/v_nail.mdl"}}},
        {"sng", "Super nailgun", "Super nailgun", {{"Super nailgun no chão", "Super nailgun on the floor", "progs/g_nail2.mdl"}, {"Super nailgun na mão", "Super nailgun in hand", "progs/v_nail2.mdl"}}},
        {"gl", "Lança-granadas", "Grenade launcher", {{"Lança-granadas no chão", "Grenade launcher on the floor", "progs/g_rock.mdl"}, {"Lança-granadas na mão", "Grenade launcher in hand", "progs/v_rock.mdl"}}},
        {"rl", "Lança-foguetes", "Rocket launcher", {{"Lança-foguetes no chão", "Rocket launcher on the floor", "progs/g_rock2.mdl"}, {"Lança-foguetes na mão", "Rocket launcher in hand", "progs/v_rock2.mdl"}}},
        {"lg", "Raio", "Lightning gun", {{"Raio no chão", "Lightning gun on the floor", "progs/g_light.mdl"}, {"Raio na mão", "Lightning gun in hand", "progs/v_light.mdl"}}},
        {"rocket", "Foguete", "Rocket", {{"Foguete", "Rocket", "progs/missile.mdl"}}},
        {"grenade", "Granada", "Grenade", {{"Granada", "Grenade", "progs/grenade.mdl"}}},
        {"nails", "Pregos", "Nails", {{"Prego", "Nail", "progs/spike.mdl"}, {"Superprego", "Super nail", "progs/s_spike.mdl"}}},
        {"bolt", "Relâmpago", "Lightning bolt", {{"Relâmpago", "Lightning bolt", "progs/bolt2.mdl"}}},
        {"armor", "Armaduras", "Armour", {{"Armadura verde", "Green armour", "progs/armor.mdl", 0}, {"Armadura amarela", "Yellow armour", "progs/armor.mdl", 1}, {"Armadura vermelha", "Red armour", "progs/armor.mdl", 2}}},
        {"power", "Quad e Pentagrama", "Quad and Pentagram", {{"Quad", "Quad", "progs/quaddama.mdl"}, {"Pentagrama", "Pentagram", "progs/invulner.mdl"}}},
        {"magic", "Anel e traje", "Ring and suit", {{"Anel", "Ring", "progs/invisibl.mdl"}, {"Traje", "Suit", "progs/suit.mdl"}}},
        {"health", "Vida", "Health", {{"Vida 15", "Health 15", "maps/b_bh10.bsp"}, {"Vida 25", "Health 25", "maps/b_bh25.bsp"}, {"Megahealth", "Megahealth", "maps/b_bh100.bsp"}}},
        {"backpack", "Mochila", "Backpack", {{"Mochila", "Backpack", "progs/backpack.mdl"}}},
        {"shells", "Cartuchos", "Shells", {{"Cartuchos 20", "Shells 20", "maps/b_shell0.bsp"}, {"Cartuchos 40", "Shells 40", "maps/b_shell1.bsp"}}},
        {"nailbox", "Caixas de pregos", "Boxes of nails", {{"Pregos 25", "Nails 25", "maps/b_nail0.bsp"}, {"Pregos 50", "Nails 50", "maps/b_nail1.bsp"}}},
        {"rocketbox", "Caixas de foguetes", "Boxes of rockets", {{"Foguetes 5", "Rockets 5", "maps/b_rock0.bsp"}, {"Foguetes 10", "Rockets 10", "maps/b_rock1.bsp"}}},
        {"cells", "Células", "Cells", {{"Células 6", "Cells 6", "maps/b_batt0.bsp"}, {"Células 12", "Cells 12", "maps/b_batt1.bsp"}}},
        {"player", "Jogador", "Player", {{"Jogador", "Player", kPlayerModel}}},
        {"goldkeys", "Chaves de ouro", "Gold keys", {{"Chave de ouro", "Gold key", "progs/w_g_key.mdl"}, {"Chave rúnica de ouro", "Gold rune key", "progs/m_g_key.mdl"}, {"Cartão de ouro", "Gold key card", "progs/b_g_key.mdl"}}},
        {"silverkeys", "Chaves de prata", "Silver keys", {{"Chave de prata", "Silver key", "progs/w_s_key.mdl"}, {"Chave rúnica de prata", "Silver rune key", "progs/m_s_key.mdl"}, {"Cartão de prata", "Silver key card", "progs/b_s_key.mdl"}}},
    };
    return all;
}
const Rack* rackOf(const std::string& id) {
    const auto it = std::find_if(racks().begin(), racks().end(), [&](const Rack& r) { return id == r.id; });
    return it == racks().end() ? nullptr : &*it;
}
std::string skinsOf(const std::string& model) { return model == kPlayerModel ? "player" : weaponOf(model); }
std::vector<int> looksOf(const std::string& model, const Gallery& g) {
    std::vector<int> arts = {kArtQuake, kArtNquake, kArtCamquake};
    if (model != kPlayerModel) arts.push_back(kArtFaithful);
    if (model != kPlayerModel && model != kBolt) arts.push_back(kArtRemaster);  // our player is one of the bodies
    if (model == kBolt) arts.push_back(kArtNew);  // our own lightning
    if (const auto s = g.skins.find(skinsOf(model)); s != g.skins.end())
        for (size_t i = 0; i < std::min(model == kPlayerModel ? kGalleryBodies : kGallerySkins, s->second.size()); i++) arts.push_back(kArtSkin + static_cast<int>(i));
    return arts;
}
bool there(const Gallery& g, const std::string& model, int art) {
    if (model == kBolt && art == kArtNew) return true;  // made by the client, without a file
    const std::string key = model + "|" + std::to_string(art);
    return art == kArtQuake || (g.have.contains(key) && !g.same.contains(key));  // a look with nothing of its own is not hung twice
}
// What hangs side by side. The looks are always in the same order: Quake's, its remaster, nQuake, camQuake and ours (of the player: Quake's
// and our bodies). A look that nothing on the board has takes no column, so there is no hole in the middle. The skins of the arsenal hang
// under them, in the last columns.
constexpr size_t kColumns = 5;
struct Line { const Item* item; std::vector<int> columns; size_t first = 0, all = kColumns; };  // first: the column it starts at, of `all` on the board
std::vector<Line> linesOf(const Rack& r, const Gallery& g) {
    std::vector<int> skins;  // one that no row has takes no place
    for (const Item& it : r.rows)
        for (const int art : looksOf(it.model, g))
            if (art >= kArtSkin && there(g, it.model, art) && std::find(skins.begin(), skins.end(), art) == skins.end()) skins.push_back(art);
    std::sort(skins.begin(), skins.end());
    const auto five = [](const Item& it) { return std::vector<int>{kArtQuake, kArtFaithful, kArtNquake, kArtCamquake, it.model == kBolt ? kArtNew : kArtRemaster}; };
    bool has[kColumns] = {};
    for (const Item& it : r.rows) for (size_t c = 0; c < kColumns; c++) has[c] |= there(g, it.model, five(it)[c]);
    const size_t all = std::max(static_cast<size_t>(std::count(has, has + kColumns, true)), skins.size());
    std::vector<Line> out;
    for (const Item& it : r.rows) {
        const bool body = it.model == std::string(kPlayerModel);
        if (!body && std::any_of(skins.begin(), skins.end(), [&](int art) { return g.skins.contains(skinsOf(it.model)) && there(g, it.model, art); })) out.push_back({&it, skins, all - skins.size(), all});  // they are ours: to the right, under QWNext
        std::vector<int> looks;
        for (size_t c = 0; c < kColumns; c++) if (has[c]) looks.push_back(five(it)[c]);
        if (body) looks = skins, looks.insert(looks.begin(), kArtQuake);  // the collections have the same man as Quake: he stands there once, then our bodies
        out.push_back({&it, looks, 0, body ? looks.size() : all});
    }
    return out;
}
float cellWidth(const GalleryRack& place, const Line& l) { return place.wide / static_cast<float>(std::max(kColumns + 1, l.columns.size())); }
// Where column c of a row is: from the front, the first on the left.
void cellAt(const GalleryRack& place, const Line& l, size_t c, float off, float height, float out[3], float spread = 1) {
    const float yaw = place.yaw * 3.14159265f / 180, front[2] = {std::cos(yaw), std::sin(yaw)};
    const float side = spread * cellWidth(place, l) * (static_cast<float>(l.first + c) - (static_cast<float>(l.all) - 1) / 2);
    out[0] = place.at[0] + front[0] * off - front[1] * side, out[1] = place.at[1] + front[1] * off + front[0] * side, out[2] = place.at[2] + height;
}
float rowHeight(size_t rows, size_t row) { return kLow + (rows > 3 ? 2 * kCell / static_cast<float>(rows - 1) : kCell) * static_cast<float>(row + (rows < 3)); }
}  // namespace

void galleryPlaces(const std::string& text, Gallery& g) {
    g.racks.clear(), g.areas.clear();
    std::map<std::string, std::string> pairs;
    std::string key;
    bool value = false;
    for (size_t at = 0; at < text.size(); at++) {
        if (text[at] == '{') pairs.clear(), value = false;
        else if (text[at] == '"') {
            const size_t end = text.find('"', at + 1);
            if (end == std::string::npos) return;
            const std::string word = text.substr(at + 1, end - at - 1);
            if (value) pairs[key] = word;
            else key = word;
            value = !value;
            at = end;
        } else if (text[at] == '}')
            for (auto* list : {&g.racks, &g.areas}) {
                const auto id = pairs.find(list == &g.racks ? "rack" : "area");
                GalleryRack r;
                if (id == pairs.end() || std::sscanf(pairs["origin"].c_str(), "%f %f %f", &r.at[0], &r.at[1], &r.at[2]) != 3) continue;
                r.id = id->second;
                r.yaw = qw::realOf(pairs["angle"].c_str());
                if (const auto w = pairs.find("wide"); w != pairs.end()) r.wide = std::clamp(static_cast<float>(qw::realOf(w->second.c_str())), 256.0f, 1024.0f);
                list->push_back(r);
            }
    }
}

std::vector<std::pair<std::string, int>> galleryWanted(const Gallery& g) {
    std::vector<std::pair<std::string, int>> out;
    for (const Rack& r : racks())
        for (const Item& it : r.rows)
            for (const int art : looksOf(it.model, g)) out.push_back({it.model, art});
    return out;
}

std::vector<GalleryPiece> galleryPieces(const Gallery& g) {
    std::vector<GalleryPiece> out;
    for (const GalleryRack& place : g.racks) {
        const Rack* r = rackOf(place.id);
        if (!r) continue;
        const std::vector<Line> lines = linesOf(*r, g);
        for (size_t row = 0; row < lines.size(); row++)
            for (size_t c = 0; c < lines[row].columns.size(); c++) {
                const Item& it = *lines[row].item;
                const int art = lines[row].columns[c];
                if (!there(g, it.model, art)) continue;
                const bool body = it.model == std::string(kPlayerModel);  // stands on the floor
                GalleryPiece piece{it.model, art, {}, place.yaw, it.skin, cellWidth(place, lines[row]), it.name, it.english};
                cellAt(place, lines[row], c, body ? 22.0f : 60.0f, body ? 28 : rowHeight(lines.size(), row), piece.at);
                out.push_back(std::move(piece));
            }
    }
    return out;
}

std::vector<SceneEntity> galleryEntities(double t, const Gallery& g, int aimed, const std::function<bool(const GalleryPiece&)>& inUse, const std::vector<GalleryPiece>* kept) {
    std::vector<SceneEntity> out;
    const std::vector<GalleryPiece> own = kept ? std::vector<GalleryPiece>{} : galleryPieces(g);
    const std::vector<GalleryPiece>& pieces = kept ? *kept : own;
    constexpr float kHalf[3] = {72, 72, 72};
    for (size_t i = 0; i < pieces.size(); i++) {
        const GalleryPiece& p = pieces[i];
        if (!g.sight.sees(p.at, kHalf)) continue;  // some 200 of them, and only a room or two in view
        SceneEntity e;
        e.model = p.model == kBolt && p.art == kArtNew ? kOwnBolt : p.model;
        e.art = p.art;
        e.skinnum = p.skin;
        std::copy_n(p.at, 3, e.origin);
        e.angles[1] = p.yaw;
        e.number = kRdMaxEdicts + 17 * (1 + static_cast<int>(i));  // one number each, all at the same moment of their animation
        const bool looked = static_cast<int>(i) == aimed;
        e.shell = looked ? 0xffffff : inUse && inUse(p) ? 0xff8a1e : -1;
        if (p.model == kPlayerModel) {  // stands for 6 s, then every frame it has, ten a second; in two colours
            const int hands = g.vwep && p.art < kArtSkin ? 240 : 0;  // before that, 3 s with each weapon; a body of the player's own carries its own
            const bool empty = p.art == kArtNquake || p.art == kArtCamquake;  // theirs has the body with empty hands only
            int step = static_cast<int>(t * 10) % (hands + (empty && hands ? 0 : 203));
            e.origin[2] -= 4;
            e.colors = colorPair(4, 13);
            e.slot = kMaxClients - 1;
            if (step < hands) {
                static const char* const kHeld[] = {"w_axe", "w_shot", "w_shot2", "w_nail", "w_nail2", "w_rock", "w_rock2", "w_light"};
                e.model = "progs/vwplayer.mdl";
                e.frame = step < 30 ? 17 + step % 12 : 12 + step % 5;  // axstnd, stand
                SceneEntity w = e;
                w.model = std::string("progs/") + kHeld[step / 30] + ".mdl";
                w.colors = w.slot = -1;
                w.holder = kMaxClients - 1;
                w.number += 100000;
                out.push_back(std::move(w));
            } else {
                step -= hands;
                e.frame = step < 60 ? 12 + step % 5 : step - 60;
            }
        } else {
            const bool gun = !weaponOf(p.model).empty() || p.model == kBolt;
            e.hang[0] = std::min(p.wide - 8, gun ? 96.0f : 60.0f), e.hang[1] = gun ? 48 : 52;
            e.sideways = gun, e.turns = true;
            e.turned = static_cast<float>(std::fmod(t * 45, 360));  // all together, so that the looks compare; 8 s a turn
            if (looked) for (float& s : e.hang) s *= 1.1f;
        }
        out.push_back(std::move(e));
    }
    return out;
}

int galleryAim(const std::vector<GalleryPiece>& pieces, const float eye[3], const float forward[3]) {
    int best = -1;
    float least = 1e9f;
    for (size_t i = 0; i < pieces.size(); i++) {  // the ray and the piece's place, a square that faces as the rack does
        const GalleryPiece& p = pieces[i];
        const float yaw = p.yaw * 3.14159265f / 180, front[2] = {std::cos(yaw), std::sin(yaw)};
        const float towards = forward[0] * front[0] + forward[1] * front[1];
        if (towards > -0.05f) continue;
        const float along = ((p.at[0] - eye[0]) * front[0] + (p.at[1] - eye[1]) * front[1]) / towards;
        if (along <= 0 || along >= least) continue;
        const float d[3] = {eye[0] + along * forward[0] - p.at[0], eye[1] + along * forward[1] - p.at[1], eye[2] + along * forward[2] - p.at[2]};
        if (std::abs(d[1] * front[0] - d[0] * front[1]) < p.wide / 2 && std::abs(d[2]) < kCell / 2) least = along, best = static_cast<int>(i);
    }
    return best;
}

static std::string lookName(const GalleryPiece& p, const Gallery& g, bool english) {
    return p.art == kArtQuake ? (english ? "Classic" : "Clássico") : p.art == kArtRemaster ? "QWNext" : p.art == kArtNquake ? "nQuake" : p.art == kArtCamquake ? "camQuake" : p.art == kArtNew ? "QWNext" : p.art == kArtFaithful ? "Remaster"
                              : g.skins.at(skinsOf(p.model)).at(static_cast<size_t>(p.art - kArtSkin)).name;
}

std::string galleryArt(const GalleryPiece& p, const Gallery& g, bool english) {
    const auto s = g.same.find(p.model + "|" + std::to_string(p.art));
    return lookName(p, g, english) + (s == g.same.end() ? "" : " = " + lookName({p.model, s->second}, g, english));
}

std::string galleryCommand(const GalleryPiece& p, const Gallery& g) {
    if (p.model == kBolt) return p.art == kArtNew ? "r_shaftlook 1" : std::string("r_shaftlook 0; model_art bolt2 ") + (p.art == kArtFaithful ? "faithful" : "quake");
    const size_t slash = p.model.find_last_of('/') + 1;
    const std::string stem = p.model.substr(slash, p.model.find_last_of('.') - slash);
    const std::string skin = p.art >= kArtSkin ? g.skins.at(skinsOf(p.model)).at(static_cast<size_t>(p.art - kArtSkin)).id : "";
    if (stem == "player" && !skin.empty()) return "r_playermodel " + skin;
    const std::string word = p.art == kArtQuake ? " quake" : p.art == kArtRemaster ? " remastered" : p.art == kArtNew ? " new" : p.art == kArtNquake ? " nquake" : p.art == kArtCamquake ? " camquake" : p.art == kArtFaithful ? " faithful" : " off";
    std::string line = "model_art " + stem + word;
    if (stem.rfind("g_", 0) == 0) line += "; model_art v_" + (stem == "g_shot" ? "shot2" : stem.substr(2)) + word + "; model_art w_" + (stem == "g_shot" ? "shot2" : stem.substr(2)) + word;  // on the floor or in hand, it is one weapon
    if (stem == "player") line += "; model_art vwplayer" + word + "; r_playermodel \"\"";  // the same body with empty hands
    if (stem.rfind("v_", 0) == 0) line += "; model_art w_" + stem.substr(2) + word + (stem == "v_axe" || stem == "v_shot" ? "" : "; model_art g_" + (stem == "v_shot2" ? "shot" : stem.substr(2)) + word);
    if (!skin.empty()) line += "; weapon_skin " + weaponOf(p.model) + " " + skin;
    return line;
}

std::vector<GalleryPlate> gallerySigns(const Gallery& g, bool english) {
    static const std::map<std::string, std::pair<const char*, const char*>> kAreas = {
        {"shotguns", {"MACHADO E SHOTGUNS", "AXE AND SHOTGUNS"}}, {"nailguns", {"NAILGUNS E GRANADAS", "NAILGUNS AND GRENADES"}}, {"rockets", {"FOGUETES E RAIO", "ROCKETS AND LIGHTNING"}},
        {"ammo", {"MUNIÇÃO", "AMMO"}}, {"weapons", {"ARMAS", "WEAPONS"}}, {"projectiles", {"PROJÉTEIS", "PROJECTILES"}}, {"armour", {"ARMADURAS E PODERES", "ARMOUR AND POWER-UPS"}},
        {"supplies", {"VIDA E MUNIÇÃO", "HEALTH AND AMMO"}}, {"players", {"JOGADORES", "PLAYERS"}}, {"keys", {"CHAVES", "KEYS"}}};
    std::vector<GalleryPlate> out;
    for (const GalleryRack& a : g.areas)  // over the door, on the side of the nave, whose middle is y = 0; the mark stands 64 behind the wall
        if (const auto n = kAreas.find(a.id); n != kAreas.end()) {
            const float side = a.at[1] > 0 ? 1.0f : -1.0f;
            out.push_back({english ? n->second.second : n->second.first, {a.at[0], a.at[1] - 66 * side, 347}, side > 0 ? 270.0f : 90.0f, 330, 44});
        }
    for (const GalleryRack& place : g.racks)
        if (const Rack* r = rackOf(place.id)) {
            const float yaw = place.yaw * 3.14159265f / 180;
            const auto put = [&](const std::string& text, const float at[3], float wide, float high) { out.push_back({text, {at[0], at[1], at[2]}, place.yaw, wide, high}); };
            const float over[3] = {place.at[0] + 31 * std::cos(yaw), place.at[1] + 31 * std::sin(yaw), place.at[2] + 276};  // the frame stands out 29
            put(english ? r->english : r->name, over, 230, 32);
            const std::vector<Line> lines = linesOf(*r, g);
            if (lines.empty()) continue;
            const auto named = [&](const Line& l, float height, float off, float spread) {  // SPREAD: the pieces hang nearer, so from where one stands they look wider apart
                for (size_t c = 0; c < l.columns.size(); c++) {
                    float at[3];
                    cellAt(place, l, c, off, height, at, spread);
                    put(lookName({l.item->model, l.columns[c]}, g, english), at, std::min(cellWidth(place, l), 84.0f) - 4, 13);
                }
            };
            if (lines.back().item->model == std::string(kPlayerModel)) named(lines.back(), 120, 1.5f, 1.07f);
            else named(lines.back(), 243, 30.5f, 1.13f);  // once for the whole board, on the top of its frame, where no piece hides it
            for (size_t row = 0; row + 1 < lines.size(); row++)  // and under each skin, which has a name of its own
                if (lines[row].columns.front() >= kArtSkin) {
                    const float eye = 115, h = eye + (rowHeight(lines.size(), row) - eye) * 1.25f;  // on the wall, where the piece in front of it seems to be
                    Line beside = lines[row];
                    if (beside.columns.size() == 1 && beside.first > 0) beside.first--, named(beside, std::max(h, 10.0f), 1.5f, 1.25f);  // left of it, where the row is empty
                    else named(beside, std::max(h - 22, 10.0f), 1.5f, 1.25f);
                }
        }
    return out;
}

}  // namespace qw

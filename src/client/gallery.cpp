#include "client/gallery.h"

#include <cmath>

#include "client/arsenal.h"
#include "proto/svc.h"

namespace qw {

namespace {
struct Item {
    const char *name, *english, *model;
    int skin = 0;
    float lift = 24;  // of the origin over the floor
};
constexpr const char* kPlayerModel = "progs/player.mdl";
const std::string kBolt = "progs/bolt2.mdl";  // ours has no file: r_shaftlook
// Rows along x, eight to a row at most. The items stand as in the game: their origin 24 over the floor.
const std::vector<std::vector<Item>>& rows() {
    static const std::vector<std::vector<Item>> all = {
        {{"Jogador", "Player", kPlayerModel}, {"Armadura verde", "Green armour", "progs/armor.mdl", 0}, {"Armadura amarela", "Yellow armour", "progs/armor.mdl", 1},
         {"Armadura vermelha", "Red armour", "progs/armor.mdl", 2}, {"Quad", "Quad", "progs/quaddama.mdl"}, {"Pentagrama", "Pentagram", "progs/invulner.mdl"},
         {"Anel", "Ring", "progs/invisibl.mdl"}, {"Traje", "Suit", "progs/suit.mdl"}},
        {{"Mochila", "Backpack", "progs/backpack.mdl"}, {"Vida 15", "Health 15", "maps/b_bh10.bsp", 0, 0}, {"Vida 25", "Health 25", "maps/b_bh25.bsp", 0, 0},
         {"Megahealth", "Megahealth", "maps/b_bh100.bsp", 0, 0}, {"Foguete", "Rocket", "progs/missile.mdl", 0, 40}, {"Granada", "Grenade", "progs/grenade.mdl", 0, 40},
         {"Prego", "Nail", "progs/spike.mdl", 0, 40}, {"Superprego", "Super nail", "progs/s_spike.mdl", 0, 40}},
        {{"Cartuchos 20", "Shells 20", "maps/b_shell0.bsp", 0, 0}, {"Cartuchos 40", "Shells 40", "maps/b_shell1.bsp", 0, 0}, {"Pregos 25", "Nails 25", "maps/b_nail0.bsp", 0, 0},
         {"Pregos 50", "Nails 50", "maps/b_nail1.bsp", 0, 0}, {"Foguetes 5", "Rockets 5", "maps/b_rock0.bsp", 0, 0}, {"Foguetes 10", "Rockets 10", "maps/b_rock1.bsp", 0, 0},
         {"Células 6", "Cells 6", "maps/b_batt0.bsp", 0, 0}, {"Células 12", "Cells 12", "maps/b_batt1.bsp", 0, 0}},
        {{"Super shotgun", "Super shotgun", "progs/g_shot.mdl"}, {"Nailgun", "Nailgun", "progs/g_nail.mdl"}, {"Super nailgun", "Super nailgun", "progs/g_nail2.mdl"},
         {"Lança-granadas", "Grenade launcher", "progs/g_rock.mdl"}, {"Lança-foguetes", "Rocket launcher", "progs/g_rock2.mdl"}, {"Raio", "Lightning gun", "progs/g_light.mdl"}, {"Relâmpago", "Lightning bolt", "progs/bolt2.mdl", 0, 40}},
        {{"Machado na mão", "Axe in hand", "progs/v_axe.mdl", 0, 56}, {"Shotgun na mão", "Shotgun in hand", "progs/v_shot.mdl", 0, 56}, {"Super shotgun na mão", "Super shotgun in hand", "progs/v_shot2.mdl", 0, 56},
         {"Nailgun na mão", "Nailgun in hand", "progs/v_nail.mdl", 0, 56}, {"Super nailgun na mão", "Super nailgun in hand", "progs/v_nail2.mdl", 0, 56},
         {"Lança-granadas na mão", "Grenade launcher in hand", "progs/v_rock.mdl", 0, 56}, {"Lança-foguetes na mão", "Rocket launcher in hand", "progs/v_rock2.mdl", 0, 56},
         {"Raio na mão", "Lightning gun in hand", "progs/v_light.mdl", 0, 56}},
        {{"Chave de ouro", "Gold key", "progs/w_g_key.mdl"}, {"Chave de prata", "Silver key", "progs/w_s_key.mdl"}, {"Chave rúnica de ouro", "Gold rune key", "progs/m_g_key.mdl"},
         {"Chave rúnica de prata", "Silver rune key", "progs/m_s_key.mdl"}, {"Cartão de ouro", "Gold key card", "progs/b_g_key.mdl"}, {"Cartão de prata", "Silver key card", "progs/b_s_key.mdl"}},
    };
    return all;
}

template <class F>
void each(const Gallery& g, F&& f) {
    for (size_t r = 0; r < rows().size(); r++)
        for (size_t i = 0; i < rows()[r].size(); i++) {
            const Item& it = rows()[r][i];
            std::vector<int> arts = {kArtQuake, kArtRemaster, kArtNew};
            if (g.skins.contains(weaponOf(it.model))) arts.push_back(kArtSkin);
            const float x = -864 + 240 * static_cast<float>(i), y = -520 + 200 * static_cast<float>(r);
            if (it.model == kBolt) arts = {kArtQuake, kArtRemaster, kArtNew};
            const float n = static_cast<float>(arts.size()), step = n > 3 ? 56.0f : 64.0f;
            for (size_t a = 0; a < arts.size(); a++) f(it, arts[a], x - step * (static_cast<float>(a) - (n - 1) / 2), x, y);  // seen from the front: Quake's on the left
        }
}
bool there(const Gallery& g, const Item& it, int art) {
    if (it.model == kBolt) return art != kArtRemaster;
    return art == kArtRemaster ? g.remastered.contains(it.model) : art != kArtNew || g.fresh.contains(it.model);
}
}  // namespace

std::vector<SceneEntity> galleryEntities(double t, const Gallery& g) {
    std::vector<SceneEntity> out;
    each(g, [&](const Item& it, int art, float x, float, float y) {
        if (!there(g, it, art)) return;
        SceneEntity e;
        e.model = it.model == kBolt && art == kArtNew ? kOwnBolt : it.model;
        e.art = art;
        e.skinnum = it.skin;
        const bool box = e.model.rfind("maps/", 0) == 0;  // its origin is a corner; 32 units wide
        e.origin[0] = x - (box ? 16.0f : 0.0f);
        e.origin[1] = y - (box ? 16.0f : 0.0f);
        e.origin[2] = it.lift;
        e.angles[1] = 90;
        e.number = kRdMaxEdicts + 17 * (1 + static_cast<int>(out.size()));  // one number each, all at the same moment of their animation
        if (e.model == kPlayerModel) {  // stands for 6 s, then every frame it has, ten a second; in two colours
            const int hands = g.vwep ? 240 : 0;  // before that, 3 s with each weapon
            int step = static_cast<int>(t * 10) % (hands + 203);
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
        }
        out.push_back(std::move(e));
    });
    return out;
}

std::vector<GalleryPiece> galleryPieces(const Gallery& g) {
    std::vector<GalleryPiece> out;
    each(g, [&](const Item& it, int art, float x, float, float y) {
        if (there(g, it, art)) out.push_back({it.model, art, {x, y, it.lift + (it.lift == 0 ? 16.0f : 4.0f)}, it.name, it.english});
    });
    return out;
}

int galleryLook(const std::vector<GalleryPiece>& pieces, const float eye[3], const float forward[3]) {
    int best = -1;
    float least = 26;  // from the line of sight
    for (size_t i = 0; i < pieces.size(); i++) {
        float to[3], along = 0, away = 0;
        for (int k = 0; k < 3; k++) to[k] = pieces[i].at[k] - eye[k], along += to[k] * forward[k];
        if (along < 8 || along > 260) continue;
        for (int k = 0; k < 3; k++) away += (to[k] - along * forward[k]) * (to[k] - along * forward[k]);
        if (away = std::sqrt(away); away < least) least = away, best = static_cast<int>(i);
    }
    return best;
}

std::string galleryArt(const GalleryPiece& p, const Gallery& g, bool english) {
    return p.art == kArtQuake ? "Quake" : p.art == kArtRemaster ? (english ? "Remastered" : "Remodelado") : p.art == kArtNew ? (english ? "New" : "Novo") : g.skins.at(weaponOf(p.model));
}

std::string galleryCommand(const GalleryPiece& p, const Gallery& g) {
    if (p.model == kBolt) return p.art == kArtNew ? "r_shaftlook 1" : "r_shaftlook 0";
    const size_t slash = p.model.find_last_of('/') + 1;
    const std::string stem = p.model.substr(slash, p.model.find_last_of('.') - slash);
    const std::string word = p.art == kArtQuake ? " quake" : p.art == kArtRemaster ? " remastered" : p.art == kArtNew ? " new" : " off";
    std::string line = "model_art " + stem + word;
    if (stem == "player") line += "; model_art vwplayer" + word;              // the same body with empty hands
    if (stem.rfind("v_", 0) == 0) line += "; model_art w_" + stem.substr(2) + word;  // and the same weapon in the hands of the others
    if (p.art == kArtSkin) line += "; weapon_skin " + weaponOf(p.model) + " " + g.skins.at(weaponOf(p.model));
    return line;
}

std::vector<GalleryLabel> galleryLabels(const Gallery& g, bool english, const std::function<bool(const GalleryPiece&)>& inUse) {
    std::vector<GalleryLabel> out;
    each(g, [&](const Item& it, int art, float x, float middle, float y) {
        const float top = it.model == std::string(kPlayerModel) ? 64.0f : it.lift + 44;
        if (art == kArtQuake) out.push_back({english ? it.english : it.name, {middle, y, top + 20}});
        std::string text = galleryArt({it.model, art, {}}, g, english);
        if (!there(g, it, art)) text += english ? ": none" : ": falta";
        else if (inUse && inUse({it.model, art, {}})) text += english ? " (in use)" : " (em uso)";
        out.push_back({std::move(text), {x, y, there(g, it, art) ? top : it.lift + 24}});
    });
    return out;
}

}  // namespace qw

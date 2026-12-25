#include "client/gallery.h"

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
         {"Lança-granadas", "Grenade launcher", "progs/g_rock.mdl"}, {"Lança-foguetes", "Rocket launcher", "progs/g_rock2.mdl"}, {"Raio", "Lightning gun", "progs/g_light.mdl"}},
        {{"Machado na mão", "Axe in hand", "progs/v_axe.mdl", 0, 56}, {"Shotgun na mão", "Shotgun in hand", "progs/v_shot.mdl", 0, 56}, {"Super shotgun na mão", "Super shotgun in hand", "progs/v_shot2.mdl", 0, 56},
         {"Nailgun na mão", "Nailgun in hand", "progs/v_nail.mdl", 0, 56}, {"Super nailgun na mão", "Super nailgun in hand", "progs/v_nail2.mdl", 0, 56},
         {"Lança-granadas na mão", "Grenade launcher in hand", "progs/v_rock.mdl", 0, 56}, {"Lança-foguetes na mão", "Rocket launcher in hand", "progs/v_rock2.mdl", 0, 56},
         {"Raio na mão", "Lightning gun in hand", "progs/v_light.mdl", 0, 56}},
    };
    return all;
}

template <class F>
void each(const std::map<std::string, std::string>& skins, F&& f) {
    for (size_t r = 0; r < rows().size(); r++)
        for (size_t i = 0; i < rows()[r].size(); i++) {
            const Item& it = rows()[r][i];
            const bool third = skins.contains(weaponOf(it.model));
            const float x = -864 + 240 * static_cast<float>(i), y = -448 + 224 * static_cast<float>(r);
            for (int a = kArtQuake; a <= (third ? kArtSkin : kArtOurs); a++) f(it, a, x - 64 * (static_cast<float>(a) - (third ? 2.0f : 1.5f)), x, y);  // seen from the front: Quake's on the left
        }
}
}  // namespace

std::vector<SceneEntity> galleryEntities(double t, const std::map<std::string, std::string>& skins) {
    std::vector<SceneEntity> out;
    each(skins, [&](const Item& it, int art, float x, float, float y) {
        SceneEntity e;
        e.model = it.model;
        e.art = art;
        e.skinnum = it.skin;
        const bool box = e.model.rfind("maps/", 0) == 0;  // its origin is a corner; 32 units wide
        e.origin[0] = x - (box ? 16.0f : 0.0f);
        e.origin[1] = y - (box ? 16.0f : 0.0f);
        e.origin[2] = it.lift;
        e.angles[1] = 90;
        e.number = kRdMaxEdicts + 17 * (1 + static_cast<int>(out.size()));  // one number each, all at the same moment of their animation
        if (e.model == kPlayerModel) {  // stands for 6 s, then every frame it has, ten a second; in two colours
            const int step = static_cast<int>(t * 10) % 203;
            e.frame = step < 60 ? 12 + step % 5 : step - 60;
            e.colors = 4 << 4 | 13;
            e.slot = kMaxClients - 1;
        }
        out.push_back(std::move(e));
    });
    return out;
}

std::vector<GalleryLabel> galleryLabels(const std::map<std::string, std::string>& skins, bool english) {
    std::vector<GalleryLabel> out;
    each(skins, [&](const Item& it, int art, float x, float middle, float y) {
        const float top = it.model == std::string(kPlayerModel) ? 64.0f : it.lift + 44;
        if (art == kArtQuake) out.push_back({english ? it.english : it.name, {middle, y, top + 20}});
        out.push_back({art == kArtQuake ? "Quake" : art == kArtOurs ? (english ? "Remade" : "Remodelado") : skins.at(weaponOf(it.model)), {x, y, top}});
    });
    return out;
}

}  // namespace qw

// Loads what a scene needs into the renderer: the map (world, lightmaps, textures) and alias models on first use.
// Shared by qwnext-view and the windowed client.
#pragma once
#include <chrono>
#include <functional>
#include <algorithm>
#include <array>
#include <tuple>
#include <atomic>
#include <future>
#include <map>
#include <unordered_map>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <vector>
#include "client/gallery.h"
#include "client/scene.h"
#include "fs/vfs.h"
#include "render/renderer.h"
#include "world/bsp.h"
#include "world/lightmap.h"
#include "world/mdl.h"

namespace qw {

// The remade body in a player's colours: a picture, and two grey ones for what takes the shirt's and the trousers' colour.
Picture dressBody(Picture base, const std::optional<Picture>& shirt, const std::optional<Picture>& pants, int colors, const std::array<uint8_t, 768>& palette);

class Assets {
public:
    const std::vector<SkyTriangle>& skyFaces() const { return sky_; }  // the map's, for rain
    const std::vector<Lamp>& mapLamps() const { return lamps_; }
    Assets(const Vfs& vfs, Renderer& r) : vfs_(vfs), r_(r) {}
    // Reads gfx/palette.lmp. Call once before loadMap.
    bool loadPalette(std::string& err);
    // Loads a map and forgets every model (the renderer frees them with the old world). err names file and reason.
    // `precache` (the server's model list) lets pickup BSPs such as maps/b_shell0.bsp join the world as brush models.
    bool loadMap(const std::string& map, std::string& err, const std::vector<std::string>& precache = {});
    // The same without stopping the window: files are read and unpacked on other threads, and each step hands the
    // renderer what is ready, one model at a time. map() is empty until the world is up. false with err: no map.
    ~Assets() { stop_ = true; }  // a load still running leaves at once
    void beginMap(const std::string& map, const std::vector<std::string>& precache);
    // The models of the map that is about to go, for another Assets over the same files: the next map finds its weapons and
    // items on the GPU. Before the renderer unloads the world.
    struct Kept;
    Kept takeModels();
    void keep(Kept&& models);
    bool step(std::string& err, bool wait = false);
    // SvcParser::vwep with "" in place of what no file has; empty if the body is one of those.
    std::vector<std::string> vwepFiles(std::vector<std::string> names) const;
    bool loading() const { return prepared_.valid() || arrived_ || reading_.valid(); }
    const std::string& map() const { return map_; }
    const BspWorld* world() const { return world_ ? &*world_ : nullptr; }
    // Spawn point of the loaded map, if it has one (free camera when nobody plays, M2-D4).
    std::string sky() const { return world_ ? world_->sky : ""; }
    const std::optional<BspWorld::Spawn>& spawn() const { static const std::optional<BspWorld::Spawn> none; return world_ ? world_->spawn : none; }
    size_t faces() const { return faces_; }
    uint32_t atlasSize() const { return atlasSize_; }
    // Turns scene entities into draws: "*N" submodels and .mdl models (loaded on first sight; a model that
    // fails is reported once on stderr and then skipped). t is the time for group-frame animation.
    std::vector<DrawEntity> resolve(const Scene& scene, double t);
    // What takes the packs' textures and models (.pk3, textures/) in place of the originals; loadMap reads it.
    struct NewArt { int world = 0, weapons = 0, items = 0, players = 0; bool pack = true; std::map<std::string, std::string> skins = {}; uint32_t maxSize = 8192; std::string texturePack = {}; std::map<std::string, int> models = {}; std::string body = {}; bool colorLight = true, lumas = true; int playerMip = 0; bool cached = false; bool operator==(const NewArt&) const = default; } art;
    // colorLight: gl_loadlitfiles, the colours of the map's light, from MAP.lit or the map itself.
    // lumas: gl_lumatextures, the parts of pictures and models that shine in the dark.
    // playerMip: gl_playermip, how many times the skins of the players are halved.
    // cached: r_texturecache, large pictures come from TextureCache when they are there.
    // body: r_playermodel, progs/players/NAME.mdl for every player ("" = none); it carries its own weapon.
    // models: Settings::modelArt, stems with a look of their own.
    // pack: the backpack may change too (rulesets). skins: Settings::weaponSkins, those that are open to this player.
    Gallery gallery;  // its skins are set before its map loads, the rest is found then
    bool itemBob = false;    // cl_model_bobbing: what spins also rises and falls; if not, it stands itemHeight higher (cl_model_height)
    float itemHeight = 0;
    int simpleStands = 0;    // DrawEntity::stands of them (gl_simpleitems_orientation)
    float simpleItems = 0;  // gl_simpleitems: half the side of the pictures that stand for the items, 0 = models
    float skinLight = 1;     // r_fullbrightSkins: 0 players lit by the place, 1 fully lit
    int simpleOurs = 1;      // gl_simpleitems_ours: 0 the player's own pictures, even while our art is on, 1 our signs, 2 our little models
    std::string plateFont;  // the file of the letters on the museum's plates
    bool ownFire = false;  // r_particles 2: the map's flames are particles (Effects::flames), so resolve leaves them out
    // Applies the server's lightstyle patterns at time t (Quake steps them 10 times a second); re-uploads the
    // lightmap only when a scale changed. false with err if the upload failed.
    // fullbright (ezQuake r_fullbright): every luxel at normal light, no styles, until turned off
    bool animateLights(const std::array<std::string, 64>& patterns, double t, bool fullbright, std::string& err);

private:
    const Vfs& vfs_;
    Renderer& r_;
    std::array<uint8_t, 768> palette_{};
    std::string map_;
    size_t faces_ = 0;
    uint32_t atlasSize_ = 0;
    std::map<std::string, std::pair<int, std::optional<MdlModel>>> models_;
    std::map<std::string, std::pair<int, std::optional<MdlModel>>> spare_;  // looks that were changed for another on this map, by "model|art|skin"
    std::map<std::string, std::string> before_;  // model -> the one of spare_ that it had last
    struct Crate { std::array<float, 6> box{0, 0, 0, 32, 32, 32}; int hull = -1; };
    const Crate& crate(const std::string& model);  // of a pickup that is part of the world: how large it is, and a box just inside it that can wear an outline
    int plate(const std::string& text, float wide, float high);
    std::map<std::string, Crate> crates_;
    std::map<std::string, int> plates_;
    std::map<std::tuple<std::string, int, float, int>, std::pair<int, std::array<float, 2>>> simple_;  // model, skin, size -> sprite (-1 = none) and the middle of a box
    const std::pair<int, std::array<float, 2>>& simple(const std::string& model, int skin);
    std::map<std::string, std::vector<int>> sprites_;  // sprite name -> renderer model per frame (empty = unusable)
    std::optional<BspWorld> world_;
    // Player colours, GLQW style: one translated skin per player slot, rewritten in place when the colours change.
    struct SlotSkin {
        int model = -1, colors = -1, skin = -1;  // renderer handles; skin -1 = none made yet
        std::string name;                        // skins/NAME.pcx shown, empty = the model's skin
        bool ok = false;                         // the skin shows these colours
    };
    std::array<std::array<SlotSkin, 2>, 32> slotSkins_{};  // one for each body: a corpse (player.mdl) and who holds a gun (vwplayer.mdl) show at once
public:
    // Flags of an alias model already loaded by resolve (MdlModel::flags), 0 otherwise.
    uint32_t modelFlags(const std::string& model) const {
        auto it = models_.find(model);
        return it != models_.end() && it->second.second ? it->second.second->flags : 0;
    }
    // The scene's lights plus a 200-unit light on every EF_ROCKET model (CL_LinkPacketEntities); after resolve.
    // A skin downloaded mid-map: drop the "missing" verdict so the players wearing it are rebuilt.
    void skinArrived(const std::string& name) {
        pcxSkins_.erase(name);
        for (auto& both : slotSkins_) for (SlotSkin& s : both)
            if (s.name == name) s.colors = -2;  // no player has these colours: the next resolve rebuilds the slot
    }
    std::vector<DrawLight> lights(const Scene& scene, bool colored, float rocket = 1, int trail = 1, float scale = 1) const {  // scale: r_dynamic_scale, how bright; colored: r_colorlights; rocket: r_rocketlight, 0 to 1; trail: r_rockettrail, 8 is blue and 10 green
        std::vector<DrawLight> out;
        for (const SceneLight& l : scene.lights) {
            if (l.extra && !colored) continue;
            out.push_back({{l.origin[0], l.origin[1], l.origin[2]}, l.radius});
            if (colored) std::copy(l.color, l.color + 3, out.back().color);
        }
        for (const SceneEntity& se : scene.entities)
            if (rocket > 0 && !se.art && modelFlags(se.model) & 1) {
                out.push_back({{se.origin[0], se.origin[1], se.origin[2]}, 200 * rocket});
                if (colored && (trail == 8 || trail == 10)) out.back().color[0] = 0.45f, out.back().color[1] = trail == 8 ? 0.85f : 1.35f, out.back().color[2] = trail == 8 ? 1.35f : 0.45f;
                else if (colored) out.back().color[0] = 1.35f, out.back().color[1] = 0.85f, out.back().color[2] = 0.45f;
            }
        for (DrawLight& l : out) for (float& c : l.color) c *= scale;
        return out;
    }
private:
    // The remade player (progs/player.md3): a picture, and two grey ones for what takes the shirt's and the trousers' colour.
    struct Body { std::optional<Picture> base, shirt, pants; std::set<int> models; } body_;
    std::map<int, Body> hung_;  // by model: the bodies on the wall of the museum
    int bodySkin(int colors, int model);
    std::vector<uint8_t> dressed(const MdlModel& md, const std::string& name);  // the original skin or skins/NAME.pcx, in those colours
    int tintedSkin(const SceneEntity& e, const MdlModel& md, bool ownLayout);  // e.tint over what they wear
    int pictureSkin(const std::string& name, bool ownLayout);  // skins/NAME.png, .tga or .jpg, -1 = none; ownLayout: for the remade body
    static constexpr int kSkinComing = -2;
    int skinOf(const std::string& name, bool ownLayout, std::function<std::optional<Picture>()> make);  // all three above end here
    std::optional<Picture> skinPicture(const std::string& name, bool ownLayout) const;
    std::map<std::pair<std::string, bool>, int> pictureSkins_;  // per map; -1 = none
    bool patient_ = false;  // loadMap: nothing goes on without its picture (one frame of a viewer)
    FloorLight floor_;
    std::vector<SkyTriangle> sky_;
    std::vector<Lamp> lamps_;
    int playerSkin(int slot, int model, const MdlModel& md, int colors, const std::string& name);
    int newArt(const std::string& model) const { return newArt(model, art); }
public:
    // The models alone wear something else (weapon_skin, model_art, r_playermodel): done at once, on the same map. False = it takes a new load.
    bool wear(const NewArt& next);
    int lookOf(const std::string& model, bool shown = true) const;  // the kArt of what the settings give it; SHOWN: of those the museum has
    static int newArt(const std::string& model, const NewArt& a);
    static std::vector<WeaponSkin> ownBodies(const Vfs& vfs);  // for NewArt::body, the easiest first; NAME.txt beside one is its skin.txt
private:
    bool hasNewBox(const std::string& name) const;
    std::optional<std::vector<uint8_t>> findMd3(const std::string& stem, int which, std::string* folder = nullptr) const;  // artFolders
    NewArt artOf(int which) const;  // SceneEntity::art
public:
    struct Loaded {
        std::optional<MdlModel> mdl;
        std::vector<std::optional<Picture>> skins;    // from a pack, by number
        std::vector<std::shared_ptr<Staged>> ready;  // the model with skin 0, then the others: what the renderer prepared
    };
    Loaded readModel(const std::string& key) const;  // a model's name, or NAME|ART for one of the gallery
    Loaded readArt(const std::string& key) const;  // the same, always with what glows
private:
    void stage(Loaded& l) const;
    const std::pair<int, std::optional<MdlModel>>& addModel(const std::string& key, Loaded&& from);
    std::map<std::pair<int, int>, int> moreSkins_;  // (model handle, skin number from 1) -> renderer skin, -1 = failed
    std::map<std::string, std::optional<std::vector<uint8_t>>> pcxSkins_;  // per map: decoded skins/NAME.pcx, nullopt = missing
public:
    struct Kept { NewArt art; std::map<std::string, Loaded> models; };
private:
    NewArt wornArt_;  // what models_ were read with
    Kept kept_;
    struct Lerp { int model = -1; uint32_t cur = 0, prev = 0; double since = 0; float at[3] = {0, 0, 0}, light = 1; unsigned lit = 0; };  // light: of the floor at that place, when lit_ was lit
    unsigned lit_ = 1;  // another number whenever the map's light changes
    std::unordered_map<int64_t, Lerp> lerps_;  // per entity number, player slot or (view weapon) model name: the last pose change
    std::map<std::string, int> itemBrushes_;  // pickup BSP name -> brush model index in the world  // kept for lightmap recomposition
    LightmapAtlas atlas_;
    bool fullbright_ = false;
    std::array<float, 64> styles_{};
    struct Prepared { std::optional<BspWorld> world; std::map<std::string, int> itemBrushes; LightmapAtlas atlas; std::string err; std::vector<std::shared_ptr<Staged>> ready; std::vector<SkyTriangle> sky; std::vector<Lamp> lamps; };
    Prepared prepare(const std::string& map, const std::vector<std::string>& precache) const;
    std::optional<Prepared> arrived_;  // waits for toSend_ to be empty
    std::string next_;                 // the map being loaded
    std::vector<std::string> names_;   // its models
    std::set<std::string> pending_;    // those not in the renderer yet: resolve leaves them out
    std::atomic<bool> stop_{false};    // another map is wanted, or none: the threads leave what they have not begun
    mutable std::mutex mutex_;         // guards read_ and toSend_
    mutable std::vector<std::shared_ptr<Staged>> toSend_;
    void ahead(const std::shared_ptr<Staged>& s) const;
    std::vector<std::pair<std::string, Loaded>> read_;
    std::future<Prepared> prepared_;   // last: their threads use the members above, and a future waits for its thread
    std::future<void> freeing_;       // the pixels that the GPU already has
    std::future<void> reading_;
    std::map<std::pair<std::string, bool>, std::future<std::pair<bool, std::shared_ptr<Staged>>>> coming_;
    std::map<std::string, std::future<Loaded>> late_;  // models that resolve met and beginMap did not know of
};

}  // namespace qw

#include "client/assets.h"

#include <algorithm>
#include <cmath>
#include <functional>
#include <cstdio>
#include <cstdlib>
#include <cstring>

#include "client/textures.h"
#include "world/bsp.h"
#include "world/lightmap.h"

namespace qw {

bool Assets::loadPalette(std::string& err) {
    auto pal = vfs_.read("gfx/palette.lmp");
    if (!pal || pal->size() < 768) { err = "cannot read gfx/palette.lmp (is pak0.pak in the basedir?)"; return false; }
    std::memcpy(palette_.data(), pal->data(), 768);
    return true;
}

bool Assets::loadMap(const std::string& map, std::string& err, const std::vector<std::string>& precache) {
    models_.clear();
    sprites_.clear();
    slotSkins_ = {};  // the renderer freed them with the old world
    moreSkins_.clear();
    pcxSkins_.clear();
    itemBrushes_.clear();
    map_.clear();
    auto bsp = vfs_.read(map);
    if (!bsp) { err = "cannot read " + map; return false; }
    world_ = loadBspWorld(*bsp);
    auto& world = world_;
    if (!world) { err = map + " is not a loadable BSP (truncated, corrupt or Half-Life format)"; return false; }
    for (const std::string& name : precache) {  // pickup BSPs (ammo, health boxes); a bad one is skipped like a bad MDL
        if (name == map || name.size() < 5 || name.compare(name.size() - 4, 4, ".bsp") != 0 || itemBrushes_.count(name)) continue;
        std::optional<BspWorld> item;
        if (auto bytes = vfs_.read(name)) item = loadBspWorld(*bytes);
        if (!item || item->faces.empty()) { std::fprintf(stderr, "assets: skipping %s: missing or not a valid BSP\n", name.c_str()); continue; }
        itemBrushes_[name] = static_cast<int>(appendBspModel(*world, *item));
    }
    if (art.world || art.items) replaceTextures(vfs_, map, world->textures, art.world, art.items);
    styles_.fill(1.0f);  // until animateLights sees the server's patterns
    fullbright_ = false;
    atlas_ = buildLightmapAtlas(*world, styles_);
    LightmapAtlas& atlas = atlas_;
    if (!atlas.size) { err = map + ": lightmaps do not fit a 4096 atlas"; return false; }
    if (!r_.loadWorld(*world, atlas, palette_, err)) { err = map + ": " + err; return false; }
    for (WorldTexture& t : world->textures) t.picture = {};  // on the GPU now
    // Every model the server may show, so none stops the game when it first appears.
    std::vector<std::string> names;
    for (const std::string& n : precache)
        if (n.size() > 4 && n.compare(n.size() - 4, 4, ".mdl") == 0 && std::find(names.begin(), names.end(), n) == names.end()) names.push_back(n);
    std::vector<Loaded> loaded(names.size());
    parallel(names.size(), [&](size_t i) { loaded[i] = readModel(names[i]); });
    for (size_t i = 0; i < names.size(); i++)
        if (loaded[i].mdl) addModel(names[i], std::move(loaded[i]));  // a missing one is reported if it is ever seen
    map_ = map;
    faces_ = world->faces.size();
    atlasSize_ = atlas.size;
    return true;
}

bool Assets::animateLights(const std::array<std::string, 64>& patterns, double t, bool fullbright, std::string& err) {
    if (!world_ || !atlas_.size) return true;
    if (fullbright != fullbright_) {
        fullbright_ = fullbright;
        styles_.fill(-1);  // forces a rebuild when it turns off
        if (fullbright) {
            LightmapAtlas flat = atlas_;
            std::fill(flat.pixels.begin(), flat.pixels.end(), uint8_t(128));
            return r_.updateLightmap(flat, err);
        }
    }
    if (fullbright_) return true;
    std::array<float, 64> now;
    for (size_t i = 0; i < now.size(); i++) now[i] = lightstyleScale(patterns[i], t);
    if (now == styles_) return true;
    styles_ = now;
    updateLightmapAtlas(atlas_, *world_, styles_);
    return r_.updateLightmap(atlas_, err);
}

int Assets::playerSkin(int slot, int model, const MdlModel& md, int colors, const std::string& name) {
    if (slot < 0 || static_cast<size_t>(slot) >= slotSkins_.size()) return -1;
    SlotSkin& s = slotSkins_[slot];
    if (s.model == model && s.colors == colors && s.name == name) return s.ok ? s.skin : -1;  // done, or failed: no retry
    std::vector<uint8_t> skin = md.skin;
    if (!name.empty()) {
        auto [it, fresh] = pcxSkins_.try_emplace(name);
        if (fresh)
            if (auto bytes = vfs_.read("skins/" + name + ".pcx"))
                if ((it->second = loadPcxSkin(*bytes, md.skinWidth, md.skinHeight))) padSkin(md, *it->second);
        if (it->second) skin = *it->second;  // missing or bad: the model's skin, like QW falls back to base
    }
    translateSkin(skin, colors);
    std::string err;
    if (s.skin >= 0 && s.model == model) s.ok = r_.updateSkin(s.skin, model, skin, palette_, err);
    else {  // first use of the slot (only progs/player.mdl is coloured, so one skin per slot per map)
        const int made = r_.createSkin(model, skin, palette_, err);
        s.ok = made >= 0;
        if (s.ok) s.skin = made;
    }
    if (!s.ok) std::fprintf(stderr, "assets: player %d colours: %s\n", slot, err.c_str());
    s.model = model;
    s.colors = colors;
    s.name = name;
    return s.ok ? s.skin : -1;  // -1: the model's own skin
}

// Which of the switches rules a model. The eyes of an invisible player always stay as they are: anything easier to see
// would be a cheat (ezQuake refuses it too).
bool Assets::newArt(const std::string& model) const {
    const std::string n = model.substr(model.find_last_of('/') + 1);
    auto is = [&](std::initializer_list<const char*> starts) {
        return std::any_of(starts.begin(), starts.end(), [&](const char* s) { return n.rfind(s, 0) == 0; });
    };
    if (is({"eyes."})) return false;
    if (is({"player.", "h_player.", "gib"})) return art.players;
    return is({"v_", "g_", "missile.", "grenade.", "spike.", "s_spike.", "bolt"}) ? art.weapons : art.items;
}

// Files only, so several threads may read at once.
Assets::Loaded Assets::readModel(const std::string& name) const {
    Loaded l;
    const bool fresh = newArt(name);
    if (const auto bytes = vfs_.read(name, fresh)) l.mdl = loadMdl(*bytes);
    if (!fresh || name == "progs/player.mdl") return l;  // the player's skins (team colours, skins/*.pcx) need the model's own layout
    const std::string stem = name.substr(0, name.size() - 4);
    std::string file;
    if (const auto bytes = vfs_.read(stem + ".md3", true))
        if (auto md3 = loadMd3(*bytes, file)) {
            if (!md3->flags && l.mdl) md3->flags = l.mdl->flags;  // spins and leaves a trail as the original does
            l.mdl = std::move(md3);
        }
    if (!l.mdl) return l;
    const bool glow = name != "progs/backpack.mdl";  // a pack that shines in the dark would be a cheat (as in ezQuake)
    for (int i = 0; i <= static_cast<int>(l.mdl->moreSkins.size()); i++) {
        std::vector<std::string> names = skinNames(name, i);
        if (i == 0 && !file.empty()) names.insert(names.begin(), {file.substr(0, file.find_last_of('.')), stem});
        l.skins.push_back(loadPicture(vfs_, names, glow));
    }
    return l;
}

const std::pair<int, std::optional<MdlModel>>& Assets::addModel(const std::string& key, Loaded&& from) {
    int handle = -1;
    std::string err = "missing or not a valid MDL";
    auto pic = [&](size_t i) { return i < from.skins.size() && from.skins[i] ? &*from.skins[i] : nullptr; };
    if (from.mdl) handle = r_.loadModel(*from.mdl, palette_, err, pic(0));
    if (handle < 0) std::fprintf(stderr, "assets: skipping %s: %s\n", key.c_str(), err.c_str());
    else
        for (size_t i = 0; i < from.mdl->moreSkins.size(); i++) {
            const int skin = pic(i + 1) ? r_.createSkin(*pic(i + 1), err) : r_.createSkin(handle, from.mdl->moreSkins[i], palette_, err);
            if (skin < 0) std::fprintf(stderr, "assets: %s skin %zu: %s\n", key.c_str(), i + 1, err.c_str());
            moreSkins_[{handle, static_cast<int>(i) + 1}] = skin;
        }
    return models_.insert_or_assign(key, std::make_pair(handle, std::move(from.mdl))).first->second;
}

std::vector<DrawEntity> Assets::resolve(const Scene& scene, double t) {
    std::vector<DrawEntity> draw;
    for (const SceneEntity& se : scene.entities) {
        DrawEntity de;
        for (int k = 0; k < 3; k++) { de.origin[k] = se.origin[k]; de.angles[k] = se.angles[k]; }
        de.inHand = se.inHand;
        if (se.model.size() > 1 && se.model[0] == '*') {  // BSP submodel of the current map
            de.brush = std::atoi(se.model.c_str() + 1);
            de.pose = static_cast<uint32_t>(se.frame);
            draw.push_back(de);
            continue;
        }
        if (auto ib = itemBrushes_.find(se.model); ib != itemBrushes_.end()) {  // pickup BSP joined to the world
            de.brush = ib->second;
            de.pose = static_cast<uint32_t>(se.frame);
            draw.push_back(de);
            continue;
        }
        if (se.model.size() > 4 && se.model.compare(se.model.size() - 4, 4, ".spr") == 0) {  // one quad model per frame
            auto sp = sprites_.find(se.model);
            if (sp == sprites_.end()) {
                std::vector<int> frames;
                std::string err = "missing or not a valid SPR";
                if (auto bytes = vfs_.read(se.model))
                    if (auto quads = loadSprFrames(*bytes))
                        for (const MdlModel& q : *quads) {
                            const int h = r_.loadModel(q, palette_, err);
                            if (h < 0) { frames.clear(); break; }
                            frames.push_back(h);
                        }
                if (frames.empty()) std::fprintf(stderr, "assets: skipping %s: %s\n", se.model.c_str(), err.c_str());
                sp = sprites_.emplace(se.model, std::move(frames)).first;
            }
            if (se.frame < 0 || static_cast<size_t>(se.frame) >= sp->second.size()) continue;
            de.model = sp->second[static_cast<size_t>(se.frame)];
            draw.push_back(de);
            continue;
        }
        if (se.model.size() < 4 || se.model.compare(se.model.size() - 4, 4, ".mdl") != 0) continue;
        const int flame = ownFire ? flameKind(se) : 0;
        if (flame > 1) continue;  // nothing but fire
        static const std::string kStick = "progs/flame.mdl without fire";
        auto it = models_.find(flame ? kStick : se.model);
        if (it == models_.end()) {
            Loaded l = readModel(se.model);
            if (l.mdl && flame) dropFullbright(*l.mdl);
            addModel(flame ? kStick : se.model, std::move(l));
            it = models_.find(flame ? kStick : se.model);
        }
        if (it->second.first < 0) continue;
        de.model = it->second.first;
        // static things that share a model (torches) do not flicker as one
        de.pose = mdlPose(*it->second.second, se.frame, t + (se.number >= kRdMaxEdicts ? se.number % 17 * 0.37 : 0));
        {  // R_SetupAliasFrame lerping: a pose change blends from the old pose over 0.1 s (Quake animates at 10 Hz)
            const int64_t key = se.number > 0 ? se.number : se.slot >= 0 ? -1 - se.slot
                                : static_cast<int64_t>(std::hash<std::string>{}(se.model) | (int64_t{1} << 40));
            Lerp& l = lerps_[key];
            if (l.model != de.model || t < l.since) l = {de.model, de.pose, de.pose, t};
            else if (de.pose != l.cur) l = {de.model, de.pose, l.cur, t};
            de.pose2 = l.prev;
            de.lerp = static_cast<float>(std::min(1.0, (t - l.since) / 0.1));
        }
        if (it->second.second->flags & 8) de.angles[1] = static_cast<float>(std::fmod(t * 100, 360));  // EF_ROTATE: pickups spin
        if (se.skinnum > 0)
            if (const auto sk = moreSkins_.find({de.model, se.skinnum}); sk != moreSkins_.end()) de.skin = sk->second;  // past the last: the first, as in QW
        if (se.colors >= 0 && se.slot >= 0) de.skin = playerSkin(se.slot, de.model, *it->second.second, se.colors, se.skin);
        draw.push_back(de);
    }
    return draw;
}

}  // namespace qw

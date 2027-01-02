#include "client/assets.h"
#include "client/gallery.h"

#include "client/arsenal.h"

#include <utility>
#include <algorithm>
#include <chrono>
#include <cmath>
#include <functional>
#include <cstdio>
#include <cstdlib>
#include <cstring>

#include "client/texcache.h"
#include "client/textures.h"
#include "ui/font.h"
#include "world/bsp.h"
#include "world/lightmap.h"
#include "world/pmove.h"

namespace qw {

namespace { const std::string kPlayer = "progs/player.mdl", kEmptyHands = "progs/vwplayer.mdl"; }

bool Assets::loadPalette(std::string& err) {
    auto pal = vfs_.read("gfx/palette.lmp");
    if (!pal || pal->size() < 768) { err = "cannot read gfx/palette.lmp (is pak0.pak in the basedir?)"; return false; }
    std::memcpy(palette_.data(), pal->data(), 768);
    return true;
}

bool Assets::loadMap(const std::string& map, std::string& err, const std::vector<std::string>& precache) {
    patient_ = true;
    beginMap(map, precache);
    while (loading())
        if (!step(err, true)) return false;
    return true;
}

// Which faces are under water: several places of every triangle are asked, since part of a face may be buried in another
// brush, where the answer is "solid" and says nothing. Doors and lifts are asked where the map puts them.
void markWet(BspWorld& w, const Collision& hulls) {
    constexpr size_t kSome = 256;  // faces for a thread at a time
    parallel((w.faces.size() + kSome - 1) / kSome, [&](size_t part) {
    for (size_t i = part * kSome; i < std::min(w.faces.size(), (part + 1) * kSome); i++) {
        WorldFace& f = w.faces[i];
        if (f.texFlags & 1 || !f.lmW) continue;
        int wet = 0, dry = 0;
        for (uint32_t t = 0; t + 2 < f.indexCount; t += 3) {
            const float* v[3];
            for (uint32_t k = 0; k < 3; k++) v[k] = w.vertices[w.indices[f.firstIndex + t + k]].pos;
            float n[3], mid[3], len = 0;
            for (int k = 0; k < 3; k++) {
                const int i = (k + 1) % 3, j = (k + 2) % 3;
                n[k] = (v[1][i] - v[0][i]) * (v[2][j] - v[0][j]) - (v[1][j] - v[0][j]) * (v[2][i] - v[0][i]);
                mid[k] = (v[0][k] + v[1][k] + v[2][k]) / 3;
                len += n[k] * n[k];
            }
            if (!(len > 0)) continue;
            for (int corner = 0; corner < 4; corner++)  // near each corner, and the middle
                for (const float side : {2.0f, -2.0f}) {  // the other side is solid
                    float p[3];
                    for (int k = 0; k < 3; k++) p[k] = mid[k] + (corner < 3 ? (v[corner][k] - mid[k]) * 0.8f : 0) + n[k] / std::sqrt(len) * side;
                    const int in = hulls.pointContents(p);
                    if (in == kContentsWater || in == kContentsSlime) wet++;
                    else if (in != kContentsSolid) dry++;
                }
        }
        f.wet = wet > 0 && wet >= dry;  // ponytail: a wall that crosses the surface goes with its larger part; cut it there if it ever shows
    }
    });
}

// Files, arithmetic and what the renderer takes from any thread: runs on another one.
Assets::Prepared Assets::prepare(const std::string& map, const std::vector<std::string>& precache) const {
    Prepared p;
    auto bsp = vfs_.read(map);
    if (!bsp) { p.err = "cannot read " + map; return p; }
    p.world = loadBspWorld(*bsp);
    if (!p.world) { p.err = map + " is not a loadable BSP (truncated, corrupt or Half-Life format)"; return p; }
    if (!art.colorLight) p.world->colors.clear();
    else if (const auto lit = vfs_.read(map.substr(0, map.size() - std::min<size_t>(map.size(), 4)) + ".lit")) {
        if (!readLit(*p.world, *lit)) std::fprintf(stderr, "assets: the .lit file is not of this %s\n", map.c_str());
    }
    if (const auto hulls = Collision::load(*bsp)) markWet(*p.world, *hulls);
    p.sky = skyTriangles(*p.world);
    fillBlankTextures(vfs_, map, p.world->textures);
    const bool gallery = map == kGalleryMap;
    std::vector<std::string> boxes = precache;
    if (gallery) for (const auto& [model, look] : galleryWanted({})) if (look == kArtQuake) boxes.push_back(model);
    for (const std::string& name : boxes) {  // pickup BSPs (ammo, health boxes); a bad one is skipped like a bad MDL
        if (!gallery && hasNewBox(name)) continue;  // a pack's model stands in for it
        if (name == map || name.size() < 5 || name.compare(name.size() - 4, 4, ".bsp") != 0 || p.itemBrushes.count(name)) continue;
        std::optional<BspWorld> item;
        if (auto bytes = vfs_.read(name)) item = loadBspWorld(*bytes);
        if (!item || item->faces.empty()) { std::fprintf(stderr, "assets: skipping %s: missing or not a valid BSP\n", name.c_str()); continue; }
        p.itemBrushes[name] = static_cast<int>(appendBspModel(*p.world, *item));
        if (gallery) for (const int look : {kArtNquake, kArtCamquake, kArtFaithful}) {  // these collections have pictures for the boxes, and no models: one more box with each
            const size_t first = p.world->textures.size();
            p.itemBrushes[name + "|" + std::to_string(look)] = static_cast<int>(appendBspModel(*p.world, *item));
            for (size_t i = first; i < p.world->textures.size(); i++) p.world->textures[i].look = look - kArtQuake;
        }
    }
    if (stop_) return p;
    p.ready.resize(p.world->textures.size());
    replaceTextures(vfs_, map, p.world->textures, art.world, art.items && !gallery, art.texturePack, art.lumas, [&](size_t i) {
        if (!stop_) p.ready[i] = r_.stageTexture(p.world->textures[i], palette_), ahead(p.ready[i]);
    });
    if (stop_) return p;
    p.lamps = lamps(*p.world, palette_.data());
    std::array<float, 64> normal;
    normal.fill(1.0f);
    p.atlas = buildLightmapAtlas(*p.world, normal);
    if (!p.atlas.size) { p.err = map + ": lightmaps do not fit a 4096 atlas"; return p; }
    for (const BspWorld::Model& m : p.world->models) p.world->creases.push_back(worldCreases(*p.world, m));
    return p;
}

// For step(): to the GPU as soon as it is there, so that the memory it came through serves the next one.
void Assets::ahead(const std::shared_ptr<Staged>& s) const {
    if (!s || patient_) return;
    const std::lock_guard<std::mutex> lock(mutex_);
    toSend_.push_back(s);
}

// What addModel hands to the renderer, made on any thread.
void Assets::stage(Loaded& l) const {
    if (!l.mdl) return;
    auto pic = [&](size_t k) { return k < l.skins.size() && l.skins[k] ? &*l.skins[k] : nullptr; };
    l.ready.push_back(r_.stageModel(*l.mdl, palette_, pic(0)));
    for (size_t k = 1; k <= l.mdl->moreSkins.size(); k++) l.ready.push_back(pic(k) ? r_.stagePicture(*pic(k)) : nullptr);
}

Assets::Kept Assets::takeModels() {
    if (map_.empty() || map_ == kGalleryMap) return std::move(kept_);  // none of its own yet: those it was given
    Kept out{wornArt_, {}};
    for (auto& [key, model] : models_) {
        if (!model.second || key.find('|') != std::string::npos) continue;
        const int handle = model.first;
        Loaded l;
        l.ready.push_back(r_.reclaimModel(handle));
        if (!l.ready[0]) continue;  // another name had the same one
        for (size_t k = 1; k <= model.second->moreSkins.size(); k++) {
            const auto it = moreSkins_.find({handle, static_cast<int>(k)});
            l.ready.push_back(it == moreSkins_.end() ? nullptr : r_.reclaimSkin(it->second));
        }
        if (body_.models.contains(handle)) l.skins = {std::exchange(body_.base, {}), std::exchange(body_.shirt, {}), std::exchange(body_.pants, {})};
        l.mdl = std::move(model.second);
        out.models.emplace(key, std::move(l));
    }
    models_.clear(), spare_.clear(), before_.clear();
    return out;
}

void Assets::keep(Kept&& models) { kept_ = std::move(models); }

void Assets::beginMap(const std::string& map, const std::vector<std::string>& precache) {
    Kept kept = takeModels();
    kept_ = {};
    stop_ = true;
    prepared_ = {};  // waits for a load that was still running to leave
    arrived_.reset();
    coming_.clear();  // so do these
    late_.clear();
    reading_ = {};
    toSend_.clear();
    stop_ = false;
    read_.clear();
    pending_.clear();
    models_.clear(), spare_.clear(), before_.clear();
    sprites_.clear();
    simple_.clear();
    slotSkins_ = {};  // the renderer freed them with the old world
    moreSkins_.clear();
    body_ = {}, hung_.clear();
    pcxSkins_.clear();
    pictureSkins_.clear();
    itemBrushes_.clear();
    map_.clear();
    world_.reset();
    next_ = map;
    pictureLimit = art.maxSize;
    TextureCache::get().on = art.cached;
    // Every model the server may show, so none stops the game when it first appears.
    names_.clear();
    for (const std::string& n : precache)
        if (n.size() > 4 && (n.compare(n.size() - 4, 4, ".mdl") == 0 || hasNewBox(n)) && std::find(names_.begin(), names_.end(), n) == names_.end()) names_.push_back(n);
    if (map == kGalleryMap) {
        gallery.vwep = vfs_.read(kEmptyHands).has_value();
        gallery.have.clear(), gallery.same.clear();
        std::set<int> installed;
        gallery.sight = {};
        if (const auto b = vfs_.read(map); b && b->size() >= 12) {
            gallery.sight = Sight(*b);
            uint32_t at = 0, size = 0;
            std::memcpy(&at, &(*b)[4], 4), std::memcpy(&size, &(*b)[8], 4);
            if (at <= b->size() && size <= b->size() - at) galleryPlaces(std::string(b->begin() + at, b->begin() + at + size), gallery);
        }
        for (const auto& [model, look] : galleryWanted(gallery)) {
            const std::string stem = model.substr(0, model.size() - 4), name = stem.substr(stem.find_last_of('/') + 1);
            std::string folder;
            bool have = look == kArtQuake;
            if (look == kArtRemaster) have = findMd3(stem, 1).has_value();
            else if (look == kArtNew) have = findMd3(stem, 2, &folder) && folder != artFolders(1)[0];
            else if (look == kArtNquake || look == kArtCamquake || look == kArtFaithful) {  // the camQuake set may have only a new picture for a model of nQuake, and the remaster has nothing else
                const std::string from = artFolders(look - kArtQuake)[0];
                for (const std::string& n : {model, stem + ".md3"}) have = have || vfs_.read(from + n, true);
                for (const char* end : {".png", ".tga", ".jpg"}) have = have || (look != kArtNquake && vfs_.read(from + skinNames(model, 0)[0] + end, true));
                if (isBody(model)) have = have || vfs_.read(from + "progs/vwplayer.mdl", true);
                if (model.rfind("maps/", 0) == 0)
                    if (const auto b = vfs_.read(model))
                        if (const auto box = loadBspWorld(*b))
                            for (const WorldTexture& t : box->textures)
                                for (const char* end : {".png", ".tga", ".jpg"}) have = have || (!t.name.empty() && vfs_.read(from + "textures/bmodels/" + t.name + end, true));
            }
            else if (look >= kArtSkin && isBody(model)) have = true;
            else if (look >= kArtSkin) {
                const WeaponSkin& s = gallery.skins.at(weaponOf(model)).at(static_cast<size_t>(look - kArtSkin));
                const std::string own = "arsenal/" + s.weapon + "/" + s.id + "/" + name;
                for (const char* end : {".md3", ".mdl", "_0.png", "_0.tga", "_0.jpg"}) have = have || vfs_.read(own + end);
            }
            if (have) gallery.have.insert(model + "|" + std::to_string(look)), installed.insert(look);
        }
        for (const auto& [model, look] : galleryWanted(gallery))  // what a collection lacks is shown as the game would: with the one under it
            if (const std::string key = model + "|"; look < kArtSkin && installed.contains(look) && !gallery.have.contains(key + std::to_string(look))) {
                gallery.same[key + std::to_string(look)] = look == kArtCamquake && gallery.have.contains(key + std::to_string(kArtNquake)) && !gallery.same.contains(key + std::to_string(kArtNquake)) ? kArtNquake : kArtQuake;
                gallery.have.insert(key + std::to_string(look));
            }
        for (int second = 0; second <= 24; second += 3)  // every weapon that the player there shows
            for (const SceneEntity& e : galleryEntities(second, gallery))
                if (e.model.rfind("maps/", 0) != 0 || (e.art != kArtQuake && e.art != kArtNquake && e.art != kArtCamquake && e.art != kArtFaithful))
                    if (const std::string key = e.model + "|" + std::to_string(e.art); std::find(names_.begin(), names_.end(), key) == names_.end()) names_.push_back(key);
    }
    std::vector<std::string> wanted;
    const bool same = map != kGalleryMap && kept.art == art;
    wornArt_ = art;
    for (const std::string& n : names_)
        if (const auto it = same ? kept.models.find(n) : kept.models.end(); it != kept.models.end()) read_.emplace_back(n, std::move(it->second));
        else wanted.push_back(n);
    prepared_ = std::async(std::launch::async, [this, map, precache] { return prepare(map, precache); });
    reading_ = std::async(std::launch::async, [this, wanted = std::move(wanted)] {  // beside the map; step() hands them over once the world is in
        parallel(wanted.size(), [&](size_t i) {
            if (stop_) return;
            Loaded l = readModel(wanted[i]);
            if (l.mdl) {
                weld(*l.mdl);
                stage(l);
                for (const auto& s : l.ready) ahead(s);
            }
            const std::lock_guard<std::mutex> lock(mutex_);
            read_.emplace_back(wanted[i], std::move(l));
        });
    });
}

std::vector<std::string> Assets::vwepFiles(std::vector<std::string> names) const {
    for (std::string& n : names)
        if (n != "-" && !vfs_.read(n)) n.clear();
    if (!names.empty() && names[0].empty()) names.clear();
    return names;
}

bool Assets::step(std::string& err, bool wait) {
    constexpr auto kBudget = std::chrono::milliseconds(3);  // of a frame, for what a map still has to hand over
    auto done = [&](const auto& f) { return wait || f.wait_for(std::chrono::seconds(0)) == std::future_status::ready; };
    for (const auto from = std::chrono::steady_clock::now(); std::chrono::steady_clock::now() - from < kBudget;) {
        std::shared_ptr<Staged> next;
        {
            const std::lock_guard<std::mutex> lock(mutex_);
            if (toSend_.empty()) break;
            next = std::move(toSend_.back());
            toSend_.pop_back();
        }
        if (!r_.sendAhead(*next, err)) return false;
    }
    if (prepared_.valid()) {
        if (!done(prepared_)) return true;
        arrived_ = prepared_.get();
        if (!arrived_->err.empty()) { err = arrived_->err; arrived_.reset(); return false; }
    }
    if (arrived_) {
        if (const std::lock_guard<std::mutex> lock(mutex_); !toSend_.empty()) return true;
        Prepared p = std::move(*arrived_);
        arrived_.reset();
        world_ = std::move(p.world);
        itemBrushes_ = std::move(p.itemBrushes);
        atlas_ = std::move(p.atlas);
        lit_++;
        styles_.fill(1.0f);  // until animateLights sees the server's patterns
        fullbright_ = false;
        if (!r_.loadWorld(*world_, atlas_, palette_, err, p.ready)) { err = next_ + ": " + err; return false; }
        std::vector<Picture> sent;  // on the GPU now; freeing them takes Windows 5 ms, so another thread does
        for (WorldTexture& t : world_->textures) sent.push_back(std::exchange(t.picture, {}));
        floor_ = FloorLight(*world_);
        sky_ = std::move(p.sky);
        lamps_ = std::move(p.lamps);
        map_ = next_;
        faces_ = world_->faces.size();
        atlasSize_ = atlas_.size;
        pending_ = {names_.begin(), names_.end()};
        freeing_ = std::async(std::launch::async, [sent = std::move(sent)]() mutable { sent = {}; });
        return true;
    }
    if (!reading_.valid()) return true;
    const bool last = done(reading_);
    if (last && wait) reading_.wait();
    const auto from = std::chrono::steady_clock::now();
    do {
        std::pair<std::string, Loaded> one;
        {
            const std::lock_guard<std::mutex> lock(mutex_);
            if (read_.empty()) {
                if (last) { reading_.get(); pending_.clear(); }
                return true;
            }
            one = std::move(read_.back());
            read_.pop_back();
        }
        if (one.second.mdl && !models_.count(one.first)) addModel(one.first, std::move(one.second));  // a missing one is reported if it is ever seen
        pending_.erase(one.first);
    } while (wait || std::chrono::steady_clock::now() - from < kBudget);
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
    const auto [first, last] = updateLightmapAtlas(atlas_, *world_, now, styles_[0] < 0 ? nullptr : &styles_);
    styles_ = now;
    lit_++;
    return first >= last || r_.updateLightmap(atlas_, err, first, last);
}

std::vector<uint8_t> Assets::dressed(const MdlModel& md, const std::string& name) {
    std::vector<uint8_t> skin = md.skin;
    if (!name.empty()) {
        auto [it, fresh] = pcxSkins_.try_emplace(name);
        if (fresh)
            if (auto bytes = vfs_.read("skins/" + name + ".pcx"))
                if ((it->second = loadPcxSkin(*bytes, md.skinWidth, md.skinHeight))) padSkin(md, *it->second);
        if (it->second) skin = *it->second;  // missing or bad: the model's skin, like QW falls back to base
    }
    return skin;
}

int Assets::playerSkin(int slot, int model, const MdlModel& md, int colors, const std::string& name) {
    if (slot < 0 || static_cast<size_t>(slot) >= slotSkins_.size()) return -1;
    if (art.playerMip) {  // a picture of its own size, which the slots below cannot hold
        const std::string key = "/small/" + name + "/" + std::to_string(colors) + "/" + std::to_string(model);
        if (const auto it = pictureSkins_.find({key, false}); it != pictureSkins_.end() && it->second != kSkinComing) return it->second;
        std::vector<uint8_t> plain;  // dressed() keeps a cache of its own: not for a thread
        if (!pictureSkins_.contains({key, false})) plain = dressed(md, name);
        return std::max(skinOf(key, false, [this, colors, plain = std::move(plain), w = md.skinWidth, h = md.skinHeight] { return std::optional(Picture{w, h, paletteToRgba(plain, playerPalette(palette_, colors))}); }), -1);
    }
    auto& both = slotSkins_[static_cast<size_t>(slot)];
    SlotSkin& s = both[0].model == model || both[0].model < 0 ? both[0] : both[1];
    if (s.model == model && s.colors == colors && s.name == name) return s.ok ? s.skin : -1;  // done, or failed: no retry
    const std::vector<uint8_t> skin = dressed(md, name);
    std::string err;
    if (s.skin >= 0 && s.model == model) s.ok = r_.updateSkin(s.skin, model, skin, playerPalette(palette_, colors), err);
    else {  // first use of the slot (the two bodies are all that is coloured, so two skins per slot per map)
        const int made = r_.createSkin(model, skin, playerPalette(palette_, colors), err);
        s.ok = made >= 0;
        if (s.ok) s.skin = made;
    }
    if (!s.ok) std::fprintf(stderr, "assets: player %d colours: %s\n", slot, err.c_str());
    s.model = model;
    s.colors = colors;
    s.name = name;
    return s.ok ? s.skin : -1;  // -1: the model's own skin
}

// ezQuake's 24-bit skins end here, and the colours of the remade body: a picture made on a thread of its own, since a big one
// takes 30 ms and is first asked for when an enemy comes into view. kSkinComing until it is there.
int Assets::skinOf(const std::string& name, bool ownLayout, std::function<std::optional<Picture>()> make) {
    const std::pair key(name, ownLayout);
    const auto [it, fresh] = pictureSkins_.try_emplace(key, kSkinComing);
    if (fresh)
        coming_[key] = std::async(std::launch::async, [this, make = std::move(make)]() -> std::pair<bool, std::shared_ptr<Staged>> {
            std::optional<Picture> p = make();
            if (p && art.playerMip) p = shrink(*p, std::max(296u >> art.playerMip, 1u));  // counted from the size of Quake's own skin
            return {p.has_value(), p ? r_.stagePicture(*p) : nullptr};
        });
    const auto c = coming_.find(key);
    if (c == coming_.end() || (!patient_ && c->second.wait_for(std::chrono::seconds(0)) != std::future_status::ready)) return it->second;
    const auto [made, staged] = c->second.get();
    coming_.erase(c);
    std::string err = "no memory for it";
    it->second = staged ? r_.createSkin({}, err, staged) : -1;
    if (made && it->second < 0) std::fprintf(stderr, "assets: skin %s: %s\n", name.c_str(), err.c_str());
    return it->second;
}

int Assets::pictureSkin(const std::string& name, bool ownLayout) {
    return skinOf(name, ownLayout, [this, name, ownLayout] { return skinPicture(name, ownLayout); });
}

// ezQuake's 24-bit skins: worn as they are, without the player's colours. The remade body has a layout of its own: a skin
// of one colour dresses it too, shaded by its own picture unless flat; one with a face and clothes does not fit (nothing).
std::optional<Picture> Assets::skinPicture(const std::string& name, bool ownLayout) const {
    auto p = loadPicture(vfs_, {"skins/" + name});
    if (!p) return p;
    if (ownLayout) {
        double sum[3] = {0, 0, 0}, square = 0;
        size_t n = 0, hue[3] = {0, 0, 0};
        const size_t all = p->rgba.size() / 4;
        for (size_t i = 0; i < p->rgba.size(); i += 4) {
            const uint8_t* c = &p->rgba[i];
            const int top = std::max({c[0], c[1], c[2]}), low = std::min({c[0], c[1], c[2]});
            if (top < 48) continue;  // the black around the figure
            n++;
            for (int k = 0; k < 3; k++) sum[k] += c[k];
            square += double(top) * top;
            if (top - low > top / 3) hue[c[0] == top ? 0 : c[1] == top ? 1 : 2]++;
        }
        if (!n) return std::nullopt;
        double most = 0;
        for (double& c : sum) c /= static_cast<double>(n), most = std::max(most, c);
        const bool flat = n > all * 9 / 10 && square / n - most * most < 400, one = std::max({hue[0], hue[1], hue[2]}) > n * 8 / 10;
        if (flat || !body_.base) { if (!flat) return std::nullopt; }
        else if (!one) return std::nullopt;
        else {
            p = *body_.base;
            for (size_t i = 0; i < p->rgba.size(); i += 4) {
                int grey = std::max({p->rgba[i], p->rgba[i + 1], p->rgba[i + 2]});
                for (const auto* layer : {&body_.shirt, &body_.pants})
                    if (*layer && (*layer)->rgba.size() == p->rgba.size()) grey = std::max<int>(grey, (*layer)->rgba[i]);
                const double shade = (0.45 + 0.75 * grey / 255) * 255 / most;
                for (int k = 0; k < 3; k++) p->rgba[i + k] = static_cast<uint8_t>(std::min(255.0, sum[k] * std::min(shade, 255 / most)));
                p->rgba[i + 3] = 0;
            }
        }
    }
    return p;
}

// Skin_ApplyRGBColor of ezQuake. Mode 0 is the colour alone: one pixel does for any layout.
int Assets::tintedSkin(const SceneEntity& e, const MdlModel& md, bool ownLayout) {
    const std::string look = e.tintMode ? "/" + e.skin + "/" + std::to_string(e.colors) : "";  // no name has a '#'
    const std::string name = "#" + std::to_string(e.tint) + "/" + std::to_string(e.tintMode) + look;
    if (const auto it = pictureSkins_.find({name, ownLayout}); it != pictureSkins_.end() && it->second != kSkinComing) return it->second;
    std::vector<uint8_t> plain;  // dressed() keeps a cache of its own: not for a thread
    if (e.tintMode && !ownLayout && !pictureSkins_.contains({name, ownLayout})) plain = dressed(md, e.skin);
    return skinOf(name, ownLayout, [this, tint = e.tint, mode = e.tintMode, skin = e.skin, colors = e.colors, ownLayout, plain = std::move(plain), w = md.skinWidth, h = md.skinHeight] {
        std::optional<Picture> p;
        if (!mode) p = Picture{1, 1, {0, 0, 0, 0}};
        else if (ownLayout) p = body_.base;
        else if (!skin.empty()) p = loadPicture(vfs_, {"skins/" + skin});
        if (!p) p = Picture{w, h, paletteToRgba(plain, playerPalette(palette_, colors))};
        for (size_t i = 0; i < p->rgba.size(); i++) {
            if (i % 4 == 3) continue;
            const int c = tint >> (16 - 8 * static_cast<int>(i % 4)) & 255, was = p->rgba[i];
            p->rgba[i] = static_cast<uint8_t>(mode == 0 ? c : mode == 2 ? c * (255 - was) / 255 : mode == 4 ? std::min(255, was + c) : c * was / 255);
        }
        return p;
    });
}

// FTE's layers: NAME_shirt and NAME_pants, grey, take the player's colours. The grey picks the shade in the palette's row.
Picture dressBody(Picture p, const std::optional<Picture>& shirt, const std::optional<Picture>& pants, int colors, const std::array<uint8_t, 768>& palette) {
    for (const auto& [layer, color] : {std::pair{&shirt, topOf(colors)}, std::pair{&pants, bottomOf(colors)}}) {
        if (!*layer || (*layer)->rgba.size() != p.rgba.size()) continue;
        std::array<std::array<uint8_t, 3>, 256> shade;
        for (int g = 0; g < 256; g++) {
            const float at = g / 255.0f * 15;
            const int a = static_cast<int>(at), b = std::min(15, a + 1);
            const auto low = colorShade(color, a, palette.data()), high = colorShade(color, b, palette.data());
            for (int k = 0; k < 3; k++) shade[g][k] = static_cast<uint8_t>(std::lround(low[k] + (high[k] - low[k]) * (at - a)));
        }
        const std::vector<uint8_t>& l = (*layer)->rgba;
        for (size_t i = 0; i < l.size(); i += 4)
            if (l[i])
                for (int k = 0; k < 3; k++) p.rgba[i + k] = static_cast<uint8_t>(std::min(255, p.rgba[i + k] + shade[l[i]][k]));
    }
    return p;
}

int Assets::bodySkin(int colors, int model) {
    const auto hung = hung_.find(model);
    const Body* b = hung == hung_.end() ? &body_ : &hung->second;
    if (!b->base) return -1;
    return skinOf("/body/" + (hung == hung_.end() ? "" : std::to_string(model) + "/") + std::to_string(colors), true, [this, b, colors]() -> std::optional<Picture> { return dressBody(*b->base, b->shirt, b->pants, colors, palette_); });
}

std::vector<WeaponSkin> Assets::ownBodies(const Vfs& vfs) {
    std::vector<std::string> names;
    for (const std::string& f : vfs.folders("progs/players", true))
        if ((f.ends_with(".mdl") || f.ends_with(".md3")) && skinId(f.substr(0, f.size() - 4))) names.push_back(f.substr(0, f.size() - 4));
    std::sort(names.begin(), names.end());
    names.erase(std::unique(names.begin(), names.end()), names.end());
    std::vector<WeaponSkin> out;
    for (const std::string& n : names) {
        const auto text = vfs.read("progs/players/" + n + ".txt", true);
        out.push_back(parseSkin("player", n, text ? std::string(text->begin(), text->end()) : ""));
        if (out.back().name == n) out.back().name[0] = static_cast<char>(std::toupper(static_cast<unsigned char>(n[0])));
    }
    std::stable_sort(out.begin(), out.end(), [](const WeaponSkin& a, const WeaponSkin& b) { return a.frags < b.frags; });
    return out;
}

// Which of the switches rules a model. The eyes of an invisible player always stay as they are: anything easier to see
// would be a cheat (ezQuake refuses it too).
int Assets::newArt(const std::string& model, const NewArt& art) {
    const std::string n = model.substr(model.find_last_of('/') + 1);
    auto is = [&](std::initializer_list<const char*> starts) {
        return std::any_of(starts.begin(), starts.end(), [&](const char* s) { return n.rfind(s, 0) == 0; });
    };
    if (is({"eyes."}) || (is({"backpack."}) && !art.pack)) return 0;
    if (const auto m = art.models.find(n.substr(0, n.find('.'))); m != art.models.end()) return m->second;
    if (const auto s = art.skins.find(weaponOf(model)); s != art.skins.end()) {
        if (s->second == "quake") return 0;
        if (s->second == "nquake") return 3;
        if (s->second == "camquake") return 4;
        if (s->second == "faithful") return 5;
        if (s->second == "remastered") return 1;
        if (s->second == "new") return 2;
    }
    if (is({"h_player.", "gib"}) && art.items == 5) return 5;  // the Remaster has pictures for them, on the game's own models
    if (is({"player.", "vwplayer.", "h_player.", "gib"})) return 0;  // shortcut: the new body is parked until it is rebuilt
    return is({"v_", "g_", "w_", "missile.", "grenade.", "spike.", "s_spike.", "bolt"}) ? art.weapons : art.items;
}

std::optional<std::vector<uint8_t>> Assets::findMd3(const std::string& stem, int which, std::string* folder) const {
    for (const std::string& f : artFolders(which))
        if (auto b = vfs_.read(f + stem + ".md3", true)) {
            if (folder) *folder = f;
            return b;
        }
    return std::nullopt;
}

// maps/b_*.bsp (ammo and health boxes) with a model of the same name in a pack.
bool Assets::hasNewBox(const std::string& name) const {
    return newArt(name, art) && name.rfind("maps/b_", 0) == 0 && name.size() > 11 && name.compare(name.size() - 4, 4, ".bsp") == 0 &&
           findMd3(name.substr(0, name.size() - 4), newArt(name, art)).has_value();
}

// Files only, so several threads may read at once.
Assets::NewArt Assets::artOf(int which) const {
    if (which == kArtDefault) return art;
    const int n = which == kArtQuake ? 0 : which == kArtRemaster ? 1 : which == kArtNquake ? 3 : which == kArtCamquake ? 4 : which == kArtFaithful ? 5 : 2;
    NewArt a{n, n, n, n, true};
    for (const auto& [weapon, all] : gallery.skins)
        if (const size_t i = static_cast<size_t>(which - kArtSkin); which >= kArtSkin && i < all.size()) (weapon == "player" ? a.body : a.skins[weapon]) = all[i].id;
    return a;
}

int Assets::lookOf(const std::string& model, bool shown) const {
    const std::string stem = std::filesystem::path(model).stem().string(), weapon = isBody(model) ? "player" : weaponOf(model);
    const auto have = [&](int look) { return !shown || look == kArtQuake || gallery.have.contains(model + "|" + std::to_string(look)); };
    std::string id;
    if (isBody(model)) id = art.body;
    else if (const auto s = art.skins.find(weapon); s != art.skins.end() && !art.models.contains(stem) && s->second != "quake") id = s->second;
    if (const auto s = gallery.skins.find(weapon); !id.empty() && s != gallery.skins.end())
        for (size_t i = 0; i < s->second.size(); i++)
            if (const int look = kArtSkin + static_cast<int>(i); s->second[i].id == id && have(look)) return look;
    const int look = kArtQuake + newArt(model, art);
    return have(look) ? look : kArtQuake;
}

bool Assets::wear(const NewArt& next) {
    if (loading() || map_.empty()) return false;  // its threads read art
    NewArt same = next;
    same.models = art.models, same.skins = art.skins, same.body = art.body;
    if (!(same == art)) return false;
    late_.clear();  // these read it too
    const NewArt was = art;
    const auto named = [](const std::string& model, const NewArt& a) {  // the model as A gives it
        const auto s = a.skins.find(weaponOf(model));
        const bool plain = s == a.skins.end() || a.models.contains(std::filesystem::path(model).stem().string());
        return model + "|" + std::to_string(newArt(model, a)) + "|" + (plain ? std::string() : s->second);
    };
    const auto changed = [&](const std::string& model) { return named(model, was) != named(model, next) || (isBody(model) && was.body != next.body); };
    if (map_ != kGalleryMap)
        for (const auto& [name, brush] : itemBrushes_) if (changed(name)) return false;  // these are part of the world
    if (map_ != kGalleryMap)
        for (const std::string& name : names_) if (name.rfind("maps/", 0) == 0 && changed(name)) return false;
    art = wornArt_ = next;
    simple_.clear();
    std::vector<std::string> gone;
    for (const auto& [key, model] : models_) if (key.find('|') == std::string::npos && changed(key)) gone.push_back(key);
    for (const std::string& key : gone) {  // ponytail: the renderer keeps the old one until the next map
        if (!isBody(key)) {
            auto& old = models_.at(key);
            if (old.first >= 0) before_[key] = named(key, was), spare_[before_[key]] = std::move(old);
            if (const auto back = spare_.find(named(key, next)); back != spare_.end()) {
                models_[key] = back->second;  // chosen before: back at once
                continue;
            }
        }
        models_.erase(key);
        if (key.find("/v_") != std::string::npos) continue;  // that one has no flash
        if (const auto up = models_.find(key + "|" + std::to_string(lookOf(key, false))); up != models_.end()) models_[key] = std::pair(up->second);  // the museum shows it already
    }
    return true;
}

// 30 units of lightning along x: a thin core that starts and ends on the axis, so any turn of the next piece joins it, and
// two finer threads around it.
static MdlModel ownBolt() {
    MdlModel m;
    m.skinWidth = 2, m.skinHeight = 1, m.skin = {0, 0};
    using V = std::array<float, 3>;
    const auto tube = [&](std::vector<V> path, float thick, float u) {
        constexpr int kSides = 5;
        const auto ring = [&](size_t i, int k) {
            const float a = static_cast<float>(k % kSides) * 6.2831853f / kSides, r = thick * (path[i][0] <= 0 || path[i][0] >= 30 || thick > 0.3f ? 1.0f : 0.8f);
            return MdlVertex{{path[i][0], path[i][1] + r * std::cos(a), path[i][2] + r * std::sin(a)}, {u, path[i][0] / 30}};  // the colour is one along it, but a texture read at one point only has no size to filter by: black dots
        };
        for (size_t i = 0; i + 1 < path.size(); i++)
            for (int k = 0; k < kSides; k++)
                for (const auto& [a, b] : {std::pair{i, k}, {i, k + 1}, {i + 1, k}, {i + 1, k}, {i, k + 1}, {i + 1, k + 1}}) m.poses.push_back(ring(a, b));
    };
    tube({{0, 0, 0}, {3, 0.9f, -0.5f}, {7, -0.8f, 0.6f}, {11, 0.5f, 1.2f}, {15, 1.1f, -0.7f}, {19, -0.9f, -0.9f}, {23, -0.4f, 1.0f}, {27, 0.8f, 0.3f}, {30, 0, 0}}, 0.5f, 0.5f);
    tube({{0, 0, 0}, {4, -1.6f, 1.8f}, {9, -2.7f, 0.4f}, {13, -1.2f, 2.3f}, {18, -2.4f, 1.0f}, {24, -0.9f, 2.0f}, {30, 0, 0}}, 0.18f, 1.5f);
    tube({{0, 0, 0}, {5, 2.0f, -1.2f}, {10, 1.1f, -2.6f}, {16, 2.7f, -1.4f}, {21, 1.3f, -2.2f}, {26, 1.8f, -0.6f}, {30, 0, 0}}, 0.18f, 1.5f);
    m.vertsPerPose = static_cast<uint32_t>(m.poses.size());
    m.frameFirstPose = {0};
    m.frameNumPoses = {1};
    m.frameTimes.resize(1);
    return m;
}

Assets::Loaded Assets::readModel(const std::string& key) const {
    Loaded l = readArt(key);
    if (l.mdl && key.find("/v_") != std::string::npos && key.find('|') != std::string::npos) dropFlash(*l.mdl);  // on a rack nothing shoots
    if (art.lumas || !l.mdl || isBody(key.substr(0, key.find('|')))) return l;  // the bodies have their own way to be painted, and nothing that shines
    const size_t all = l.mdl->moreSkins.size() + 1;
    for (size_t k = 0; k < all; k++) {
        const std::vector<uint8_t>& own = k ? l.mdl->moreSkins[k - 1] : l.mdl->skin;
        if ((k < l.skins.size() && l.skins[k]) || own.size() != size_t{l.mdl->skinWidth} * l.mdl->skinHeight || std::none_of(own.begin(), own.end(), [](uint8_t c) { return c >= 224 && c != 255; })) continue;
        l.skins.resize(std::max(l.skins.size(), k + 1));
        Picture p{l.mdl->skinWidth, l.mdl->skinHeight, paletteToRgba(own, palette_)};
        for (size_t i = 3; i < p.rgba.size(); i += 4) p.rgba[i] = 0;  // the share that shines
        l.skins[k] = std::move(p);
    }
    return l;
}

Assets::Loaded Assets::readArt(const std::string& key) const {
    if (key.rfind(kOwnBolt, 0) == 0) return {ownBolt(), {Picture{2, 1, {176, 218, 255, 255, 88, 168, 255, 255}}}};
    const size_t bar = key.find('|');
    const std::string name = key.substr(0, bar);
    const NewArt art = artOf(bar == std::string::npos ? kArtDefault : std::atoi(key.c_str() + bar + 1));
    Loaded l;
    if (!art.body.empty() && isBody(name)) {  // the player's own file; one that cannot do every frame of the server's is left alone
        const std::string own = "progs/players/" + art.body;
        std::string asked;
        if (const auto bytes = vfs_.read(own + ".md3", true))  // a fine one, with a picture and the two grey layers of the team colours
            if ((l.mdl = loadMd3(*bytes, asked)) && l.mdl->frameFirstPose.size() >= 143) {
                for (const char* layer : {"", "_shirt", "_pants"}) l.skins.push_back(loadPicture(vfs_, {own + "_0" + layer}, false));
                if (l.skins[0]) return l;
                l.skins.clear();
            }
        if (const auto bytes = vfs_.read(own + ".mdl", true))
            if ((l.mdl = loadMdl(*bytes)) && l.mdl->frameFirstPose.size() >= 143) return l;
    }
    l.mdl.reset();
    const int fresh = newArt(name, art);
    if (const auto bytes = vfs_.read(name, false)) l.mdl = loadMdl(*bytes);  // of a pickup BSP: none
    const size_t skins = l.mdl ? l.mdl->moreSkins.size() : 0;
    if (!fresh) return l;
    if (fresh >= 3) {
        const std::vector<std::string> folders = artFolders(fresh);
        Loaded imported;
        const std::string stem = name.substr(0, name.size() - 4);
        std::string texture;
        for (const std::string& f : folders) {
            if (imported.mdl) break;
            if (const auto bytes = vfs_.read(f + name, true)) imported.mdl = loadMdl(*bytes);
            if (const auto bytes = vfs_.read(f + stem + ".md3", true))
                if (auto md3 = loadMd3(*bytes, texture)) imported.mdl = std::move(md3);
        }
        if (!imported.mdl) imported.mdl = l.mdl;
        if (!imported.mdl) return l;
        if (l.mdl) imported.mdl->flags = l.mdl->flags;
        for (int i = 0; i <= static_cast<int>(imported.mdl->moreSkins.size()); i++) {
            std::vector<std::string> names;
            for (const std::string& f : folders) {
                if (i == 0 && !texture.empty()) {
                    const std::string asked = texture.substr(0, texture.find_last_of('.'));
                    names.push_back(f + asked);
                    names.push_back(f + "progs/" + asked.substr(asked.find_last_of('/') + 1));
                }
                for (const std::string& n : skinNames(name, i)) names.push_back(f + n);
            }
            imported.skins.push_back(loadPicture(vfs_, names, art.lumas, !isBody(name)));
        }
        return imported;
    }
    const std::string stem = name.substr(0, name.size() - 4);
    std::string file, folder;
    const auto worn = art.skins.find(weaponOf(name));
    if (worn != art.skins.end() && !art.models.contains(stem.substr(stem.find_last_of('/') + 1))) {  // a weapon skin: its own model, its own pictures over ours, or both
        const std::string own = "arsenal/" + worn->first + "/" + worn->second + "/" + stem.substr(stem.find_last_of('/') + 1);
        std::optional<MdlModel> m;
        if (const auto b = vfs_.read(own + ".md3")) m = loadMd3(*b, file);
        else if (const auto d = vfs_.read(own + ".mdl")) m = loadMdl(*d);
        auto picture = loadPicture(vfs_, {own + "_0"}, art.lumas, true);
        if (m && l.mdl && !fitModel(*l.mdl, *m)) {
            std::fprintf(stderr, "assets: %s has %zu frames and the game's has %zu: not used\n", own.c_str(), m->frameNumPoses.size(), l.mdl->frameNumPoses.size());
            m.reset();
            picture.reset();
        }
        if (m) {
            if (l.mdl) m->flags = l.mdl->flags;
            return {std::move(m), {std::move(picture)}};
        }
        file.clear();
        if (picture)
            if (const auto b = findMd3(stem, fresh))
                if (auto ours = loadMd3(*b, file)) {
                    if (l.mdl) ours->flags = l.mdl->flags;
                    return {std::move(ours), {std::move(picture)}};
                }
        file.clear();
    }
    if (const auto bytes = findMd3(stem, fresh, &folder))
        if (auto md3 = loadMd3(*bytes, file); md3 && (!isBody(name) || (l.mdl && md3->frameNumPoses.size() == l.mdl->frameNumPoses.size()))) {
            if (!md3->flags && l.mdl) md3->flags = l.mdl->flags;  // spins and leaves a trail as the original does
            l.mdl = std::move(md3);
            l.mdl->moreSkins.resize(skins);  // the armour's three colours: pictures NAME_1, NAME_2
        }
    if (!l.mdl) return l;
    if (isBody(name)) {  // the old one keeps its own skin: team colours and skins/*.pcx need its layout
        if (file.empty()) return l;
        for (const char* layer : {"", "_shirt", "_pants"}) l.skins.push_back(loadPicture(vfs_, {folder + skinNames(kPlayer, 0)[0] + layer}, !*layer));
        if (!l.skins[0]) l = {loadMdl(*vfs_.read(name, true)), {}};
        return l;
    }
    const bool glow = art.lumas && name != "progs/backpack.mdl";  // a pack that shines in the dark would be a cheat (as in ezQuake)
    for (int i = 0; i <= static_cast<int>(l.mdl->moreSkins.size()); i++) {
        std::vector<std::string> own = skinNames(name, i), names;
        if (i == 0 && !file.empty()) {  // the picture it asks for may be another model's, kept with the others
            const std::string asked = file.substr(0, file.find_last_of('.'));
            own.insert(own.begin(), {asked, stem});
            own.push_back("textures/models/" + asked.substr(asked.find_last_of('/') + 1));
        }
        std::vector<std::string> folders = artFolders(fresh);
        if (!file.empty()) folders.insert(folders.begin(), folder);  // the model's own come first
        for (const std::string& f : folders)
            for (const std::string& n : own) names.push_back(f + n);
        l.skins.push_back(loadPicture(vfs_, names, glow, true));
    }
    return l;
}

const std::pair<int, std::optional<MdlModel>>& Assets::addModel(const std::string& key, Loaded&& from) {
    int handle = -1;
    std::string err = "missing or not a valid MDL";
    auto pic = [&](size_t i) { return i < from.skins.size() && from.skins[i] ? &*from.skins[i] : nullptr; };
    from.ready.resize(from.mdl ? from.mdl->moreSkins.size() + 1 : 0);
    if (from.mdl) handle = r_.loadModel(*from.mdl, palette_, err, pic(0), from.ready[0]);
    if (handle < 0) std::fprintf(stderr, "assets: skipping %s: %s\n", key.c_str(), err.c_str());
    else
        for (size_t i = 0; i < from.mdl->moreSkins.size(); i++) {
            const int skin = pic(i + 1) || from.ready[i + 1] ? r_.createSkin(pic(i + 1) ? *pic(i + 1) : Picture{}, err, from.ready[i + 1]) : r_.createSkin(handle, from.mdl->moreSkins[i], palette_, err);
            if (skin < 0) std::fprintf(stderr, "assets: %s skin %zu: %s\n", key.c_str(), i + 1, err.c_str());
            moreSkins_[{handle, static_cast<int>(i) + 1}] = skin;
        }
    if ((key.rfind(kPlayer, 0) == 0 || key.rfind(kEmptyHands, 0) == 0) && handle >= 0 && from.skins.size() == 3) {
        if (key.find('|') != std::string::npos) {  // the museum has several, each with its own pictures
            if (from.skins[0]) hung_[handle] = {std::move(from.skins[0]), std::move(from.skins[1]), std::move(from.skins[2]), {}};
        } else if (!body_.base && from.skins[0]) body_.base = std::move(from.skins[0]), body_.shirt = std::move(from.skins[1]), body_.pants = std::move(from.skins[2]);
        body_.models.insert(handle);
    }
    if (from.mdl && handle >= 0) {  // the GPU has them; the first pose stays for padSkin
        from.mdl->poses.resize(from.mdl->vertsPerPose);
        from.mdl->poses.shrink_to_fit();
    }
    return models_.insert_or_assign(key, std::make_pair(handle, std::move(from.mdl))).first->second;
}

// R_DrawTrySimpleItem of ezQuake: a picture that faces the camera, standing on the item's origin.
const std::pair<int, std::array<float, 2>>& Assets::simple(const std::string& model, int skin) {
    const auto [it, fresh] = simple_.try_emplace({model, skin, simpleItems, simpleOurs}, -1, std::array<float, 2>{});
    if (!fresh) return it->second;
    const auto pic = loadSimple(vfs_, model, skin, simpleOurs == 3 || newArt(model) != 0 ? simpleOurs : 0);
    if (!pic) return it->second;
    MdlModel m;
    m.flags = kMdlSpriteFlag;
    m.skinWidth = pic->w;
    m.skinHeight = pic->h;
    const float s = simpleItems, w = static_cast<float>(pic->w), h = static_cast<float>(pic->h);
    const MdlVertex c[4] = {{{0, s, 2 * s}, {0.5f, 0.5f}}, {{0, -s, 2 * s}, {w - 0.5f, 0.5f}}, {{0, -s, 0}, {w - 0.5f, h - 0.5f}}, {{0, s, 0}, {0.5f, h - 0.5f}}};
    m.poses = {c[0], c[1], c[2], c[0], c[2], c[3]};
    m.vertsPerPose = 6;
    std::string err;
    it->second.first = r_.loadModel(m, palette_, err, &*pic);
    if (it->second.first < 0) std::fprintf(stderr, "assets: simple item %s: %s\n", model.c_str(), err.c_str());
    if (model.rfind("maps/", 0) == 0)  // a box has its origin in a corner: half of mins/maxs, first in lump 14
        if (const auto b = vfs_.read(model); b && b->size() >= 124) {
            uint32_t at = 0;
            std::memcpy(&at, &(*b)[4 + 14 * 8], 4);
            float box[6];
            if (at <= b->size() && b->size() - at >= sizeof box) {
                std::memcpy(box, &(*b)[at], sizeof box);
                for (int k = 0; k < 2; k++)
                    if (std::isfinite(box[k] + box[k + 3])) it->second.second[k] = (box[k] + box[k + 3]) / 2;
            }
        }
    return it->second;
}

const Assets::Crate& Assets::crate(const std::string& model) {
    const auto [it, fresh] = crates_.try_emplace(model);
    if (!fresh) return it->second;
    std::array<float, 6>& box = it->second.box;
    if (const auto b = vfs_.read(model); b && b->size() >= 124) {
        uint32_t at = 0;
        std::memcpy(&at, &(*b)[4 + 14 * 8], 4);
        float real[6];
        if (at <= b->size() && b->size() - at >= sizeof real) {
            std::memcpy(real, &(*b)[at], sizeof real);
            bool good = true;
            for (size_t k = 0; k < 3; k++) good = good && std::isfinite(real[k]) && real[k + 3] - real[k] > 4 && real[k + 3] - real[k] < 256;
            if (good) for (size_t k = 0; k < 3; k++) box[k] = real[k] - 1, box[k + 3] = real[k + 3] + 1;  // the compiler of these wrote them one unit short
        }
    }
    MdlModel m;
    m.skinWidth = m.skinHeight = 1;
    m.skin = {0};
    for (size_t axis = 0; axis < 3; axis++)
        for (const size_t high : {size_t{0}, size_t{1}}) {
            const size_t u = (axis + 1) % 3, v = (axis + 2) % 3;
            const auto corner = [&](size_t a, size_t b) {
                MdlVertex p{{0, 0, 0}, {0.5f, 0.5f}};
                p.pos[axis] = high ? box[axis + 3] - 0.1f : box[axis] + 0.1f;
                p.pos[u] = a ? box[u + 3] - 0.1f : box[u] + 0.1f, p.pos[v] = b ? box[v + 3] - 0.1f : box[v] + 0.1f;
                return p;
            };
            const MdlVertex c[4] = {corner(0, 0), corner(1, 0), corner(1, 1), corner(0, 1)};
            for (const int i : {0, 1, 2, 0, 2, 3}) m.poses.push_back(c[high ? i : (4 - i) % 4]);
        }
    for (size_t i = 0; i + 2 < m.poses.size(); i += 3) std::swap(m.poses[i + 1], m.poses[i + 2]);  // clockwise from outside, as in an MDL
    m.vertsPerPose = static_cast<uint32_t>(m.poses.size());
    weld(m);
    std::string err;
    it->second.hull = r_.loadModel(m, palette_, err);
    if (it->second.hull < 0) std::fprintf(stderr, "assets: outline of %s: %s\n", model.c_str(), err.c_str());
    return it->second;
}

// A plate of dark stone with a brass edge; its front looks along +x, its middle is the origin.
int Assets::plate(const std::string& text, float wide, float high) {
    const auto [it, fresh] = plates_.try_emplace(text + "|" + std::to_string(wide) + "|" + std::to_string(high), -1);
    if (!fresh) return it->second;
    constexpr float kFine = 6;  // points a unit
    const Picture pic = platePicture(plateFont, text, static_cast<uint32_t>(wide * kFine), static_cast<uint32_t>(high * kFine));
    if (pic.rgba.empty()) return -1;
    MdlModel m;
    m.skinWidth = pic.w, m.skinHeight = pic.h;
    const float w = static_cast<float>(pic.w), h = static_cast<float>(pic.h), y = wide / 2, z = high / 2;
    const MdlVertex c[4] = {{{0, -y, z}, {0, 0}}, {{0, y, z}, {w, 0}}, {{0, y, -z}, {w, h}}, {{0, -y, -z}, {0, h}}};
    m.poses = {c[0], c[1], c[2], c[0], c[2], c[3]};
    m.vertsPerPose = 6;
    std::string err;
    it->second = r_.loadModel(m, palette_, err, &pic);
    return it->second;
}

// SceneEntity::hang. BOX: mins and maxs of the model.
static void hangOn(const SceneEntity& se, const float box[6], DrawEntity& de) {
    const float x = box[3] - box[0], y = box[4] - box[1], z = box[5] - box[2];
    const float yaw = se.angles[1] + (se.sideways ? y > x ? 180.0f : -90.0f : 0.0f) + se.turned;
    const float wide = se.turns ? std::hypot(x, y) : se.sideways ? std::max(x, y) : y, deep = se.turns ? 0 : se.sideways ? std::min(x, y) : x;
    de.size = std::min({se.hang[0] / std::max(wide, 1.0f), se.hang[1] / std::max(z, 1.0f), 36 / std::max(deep, 1.0f), 4.0f});
    de.angles[0] = de.angles[2] = 0, de.angles[1] = yaw;
    const float a = yaw * 3.14159265f / 180, mid[3] = {(box[0] + box[3]) / 2 * de.size, (box[1] + box[4]) / 2 * de.size, (box[2] + box[5]) / 2 * de.size};
    de.origin[0] -= mid[0] * std::cos(a) - mid[1] * std::sin(a);
    de.origin[1] -= mid[0] * std::sin(a) + mid[1] * std::cos(a);
    de.origin[2] -= mid[2];
}

std::vector<DrawEntity> Assets::resolve(const Scene& scene, double t) {
    std::vector<DrawEntity> draw;
    const double turn = std::fmod(t * 100, 360);
    const float lift = itemBob ? static_cast<float>(std::sin(turn / 90 * 3.14159265358979) * 5 + 5) : std::clamp(itemHeight, 0.0f, 10.0f);
    for (const SceneEntity& se : scene.entities) {
        DrawEntity de;
        for (int k = 0; k < 3; k++) { de.origin[k] = se.origin[k]; de.angles[k] = se.angles[k]; }
        de.inHand = se.inHand;
        de.length = se.length;
        de.alpha = se.alpha;
        de.glow = se.glow;
        de.outline = se.outline;
        de.xray = se.xray;
        de.shell = se.shell;
        if (se.model.size() > 1 && se.model[0] == '*') {  // BSP submodel of the current map
            de.brush = std::atoi(se.model.c_str() + 1);
            de.pose = static_cast<uint32_t>(se.frame);
            draw.push_back(de);
            continue;
        }
        if (!se.plate.empty()) {
            if ((de.model = plate(se.plate, se.hang[0], se.hang[1])) >= 0) draw.push_back(de);
            continue;
        }
        const std::string key = se.art ? se.model + "|" + std::to_string(se.art) : se.model;
        if (simpleItems > 0 && !se.inHand && !se.art) {
            if (const auto& [sprite, middle] = simple(se.model, std::max(0, se.skinnum)); sprite >= 0) {
                de.model = sprite;
                de.stands = static_cast<uint8_t>(simpleStands);
                if (simpleStands == 3) de.angles[1] = static_cast<float>(turn);
                for (int k = 0; k < 2; k++) de.origin[k] += middle[k];
                if (itemBob || se.model.rfind("maps/", 0) != 0) de.origin[2] += lift;  // as in ezQuake, where only a box drawn as a model stays still
                draw.push_back(de);
                continue;
            }
        }
        if (auto ib = itemBrushes_.find(se.art <= kArtQuake ? se.model : se.model + "|" + std::to_string(se.art)); ib != itemBrushes_.end()) {  // pickup BSP joined to the world
            de.brush = ib->second;
            de.pose = static_cast<uint32_t>(se.frame);
            if (se.hang[0] > 0) hangOn(se, crate(se.model).box.data(), de);
            draw.push_back(de);
            if (se.shell >= 0 && (de.model = crate(se.model).hull) >= 0) de.brush = -1, de.pose = de.pose2 = 0, de.hull = true, draw.push_back(de);  // the world has no outline to draw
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
        if (se.model.size() < 4 || (se.model.compare(se.model.size() - 4, 4, ".mdl") != 0 && !models_.count(key))) continue;
        const int flame = ownFire ? flameKind(se) : 0;
        if (flame > 1) continue;  // nothing but fire
        static const std::string kStick = "progs/flame.mdl without fire";
        auto it = models_.find(flame ? kStick : key);
        if (it == models_.end()) {
            if (pending_.count(key)) continue;  // on its way
            // The server never named it (a gun of ours, a torch without its fire): read on a thread of its own, since a big
            // picture held the frame for 200 ms. Left out until then.
            const std::string name = flame ? kStick : key;
            auto late = late_.find(name);
            if (late == late_.end()) {
                late = late_.emplace(name, std::async(std::launch::async, [this, key, flame] {
                    Loaded l = readModel(key);
                    if (l.mdl) weld(*l.mdl);
                    if (l.mdl && flame) dropFullbright(*l.mdl);
                    stage(l);
                    return l;
                })).first;
            }
            if (patient_ || late->second.wait_for(std::chrono::seconds(0)) == std::future_status::ready) {
                addModel(name, late->second.get());
                late_.erase(late);
                it = models_.find(name);
            }
        }
        if (it == models_.end() || it->second.first < 0) {  // the look it had until the new one is here: a hand is never empty
            const auto had = before_.find(key);
            if (had == before_.end() || flame) continue;
            it = spare_.find(had->second);
        }
        de.model = it->second.first;
        // static things that share a model (torches) do not flicker as one
        de.pose = mdlPose(*it->second.second, se.frame, t + (se.number >= kRdMaxEdicts ? se.number % 17 * 0.37 : 0));
        Lerp* lasting = nullptr;
        {  // R_SetupAliasFrame lerping: a pose change blends from the old pose over 0.1 s (Quake animates at 10 Hz)
            const int64_t key = se.number > 0 ? se.number : se.slot >= 0 ? -1 - se.slot
                                : se.holder >= 0 ? -1000 - se.holder : static_cast<int64_t>(std::hash<std::string>{}(se.model) | (int64_t{1} << 40));
            Lerp& l = lerps_[key];
            if (l.lit != lit_ || !std::equal(l.at, l.at + 3, se.origin)) l.lit = 0;
            if (l.model != de.model || t < l.since) l.model = de.model, l.cur = l.prev = de.pose, l.since = t;
            else if (de.pose != l.cur) l.prev = l.cur, l.cur = de.pose, l.since = t;
            de.pose2 = l.prev;
            de.lerp = static_cast<float>(std::min(1.0, (t - l.since) / 0.1));
            lasting = &l;
        }
        if (se.hang[0] > 0) {
            const MdlModel& m = *it->second.second;
            float box[6] = {1e9f, 1e9f, 1e9f, -1e9f, -1e9f, -1e9f};
            for (size_t i = 0; i < std::min<size_t>(m.vertsPerPose, m.poses.size()); i++)  // ponytail: every frame, for the few of the museum
                for (int k = 0; k < 3; k++) box[k] = std::min(box[k], m.poses[i].pos[k]), box[k + 3] = std::max(box[k + 3], m.poses[i].pos[k]);
            hangOn(se, box, de);
        } else if (it->second.second->flags & 8) de.angles[1] = static_cast<float>(turn), de.origin[2] += lift;  // EF_ROTATE: pickups spin
        if (se.skinnum > 0)
            if (const auto sk = moreSkins_.find({de.model, se.skinnum}); sk != moreSkins_.end()) de.skin = sk->second;  // past the last: the first, as in QW
        const bool remade = body_.models.contains(de.model);
        const bool tinted = se.tint >= 0 && se.tintMode != 1 && se.tintMode != 3;  // those two leave the skin as it is
        if (const int worn = tinted ? tintedSkin(se, *it->second.second, remade) : -1; worn != -1) de.skin = std::max(worn, -1);
        else if (const int worn = isBody(se.model) && !se.skin.empty() ? pictureSkin(se.skin, remade) : -1; worn != -1) de.skin = std::max(worn, -1);
        else if (se.colors >= 0 && remade) de.skin = std::max(bodySkin(se.colors, de.model), -1);
        else if (se.colors >= 0 && se.slot >= 0) de.skin = playerSkin(se.slot, de.model, *it->second.second, se.colors, se.skin);
        // R_AliasModelStandardLighting: the light of the floor below. Fire and lightning shine; nothing goes fully dark.
        const bool shines = se.model.rfind("progs/bolt", 0) == 0 || se.model.rfind("progs/flame", 0) == 0;
        if (se.shines) de.fullLight = true;
        else if (!shines && !fullbright_) {  // most of what a map shows stands still: looked up once
            if (!lasting->lit) lasting->light = std::clamp(floor_.at(atlas_, de.origin), 0.3f, 1.0f), lasting->lit = lit_, std::copy_n(se.origin, 3, lasting->at);
            de.light = se.hang[0] > 0 ? 1.0f : lasting->light;
            de.shaded = true;
        }
        if (isBody(se.model) && se.colors >= 0) {  // r_fullbrightSkins
            de.light = std::max(de.light, (8 + 120 * skinLight) / 128);
            de.fullLight = skinLight >= 1;
        }
        draw.push_back(de);
    }
    return draw;
}

}  // namespace qw

#include "client/assets.h"

#include <cstdio>
#include <cstdlib>
#include <cstring>

#include "world/bsp.h"
#include "world/lightmap.h"

namespace qw {

bool Assets::loadPalette(std::string& err) {
    auto pal = vfs_.read("gfx/palette.lmp");
    if (!pal || pal->size() < 768) { err = "cannot read gfx/palette.lmp (is pak0.pak in the basedir?)"; return false; }
    std::memcpy(palette_.data(), pal->data(), 768);
    return true;
}

bool Assets::loadMap(const std::string& map, std::string& err) {
    models_.clear();
    map_.clear();
    auto bsp = vfs_.read(map);
    if (!bsp) { err = "cannot read " + map; return false; }
    world_ = loadBspWorld(*bsp);
    auto& world = world_;
    if (!world) { err = map + " is not a loadable BSP (truncated, corrupt or Half-Life format)"; return false; }
    styles_.fill(1.0f);  // until animateLights sees the server's patterns
    atlas_ = buildLightmapAtlas(*world, styles_);
    LightmapAtlas& atlas = atlas_;
    if (!atlas.size) { err = map + ": lightmaps do not fit a 4096 atlas"; return false; }
    if (!r_.loadWorld(*world, atlas, palette_, err)) { err = map + ": " + err; return false; }
    map_ = map;
    faces_ = world->faces.size();
    atlasSize_ = atlas.size;
    return true;
}

bool Assets::animateLights(const std::array<std::string, 64>& patterns, double t, std::string& err) {
    if (!world_ || !atlas_.size) return true;
    std::array<float, 64> now;
    for (size_t i = 0; i < now.size(); i++) now[i] = lightstyleScale(patterns[i], t);
    if (now == styles_) return true;
    styles_ = now;
    updateLightmapAtlas(atlas_, *world_, styles_);
    return r_.updateLightmap(atlas_, err);
}

std::vector<DrawEntity> Assets::resolve(const Scene& scene, double t) {
    std::vector<DrawEntity> draw;
    for (const SceneEntity& se : scene.entities) {
        DrawEntity de;
        for (int k = 0; k < 3; k++) { de.origin[k] = se.origin[k]; de.angles[k] = se.angles[k]; }
        if (se.model.size() > 1 && se.model[0] == '*') {  // BSP submodel of the current map
            de.brush = std::atoi(se.model.c_str() + 1);
            draw.push_back(de);
            continue;
        }
        if (se.model.size() < 4 || se.model.compare(se.model.size() - 4, 4, ".mdl") != 0) continue;  // sprites: later
        auto it = models_.find(se.model);
        if (it == models_.end()) {
            std::optional<MdlModel> md;
            int handle = -1;
            std::string err = "missing or not a valid MDL";
            if (auto bytes = vfs_.read(se.model)) md = loadMdl(*bytes);
            if (md) handle = r_.loadModel(*md, palette_, err);
            if (handle < 0) std::fprintf(stderr, "assets: skipping %s: %s\n", se.model.c_str(), err.c_str());
            it = models_.emplace(se.model, std::make_pair(handle, std::move(md))).first;
        }
        if (it->second.first < 0) continue;
        de.model = it->second.first;
        de.pose = mdlPose(*it->second.second, se.frame, t);
        draw.push_back(de);
    }
    return draw;
}

}  // namespace qw

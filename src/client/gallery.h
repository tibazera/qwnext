// The model gallery (map galeria, made by tools/gallery_map.py): every model we have remade, in a hall one can walk in,
// with Quake's, the remastered, the new one and an arsenal skin side by side. The server knows nothing of them: the client adds them to the scene.
#pragma once
#include <map>
#include <set>
#include <string>
#include <vector>

#include "client/scene.h"

namespace qw {

inline constexpr const char* kGalleryMap = "maps/galeria.bsp";

struct GalleryLabel {
    std::string text;
    float at[3];
};
// What there is to show beside Quake's own and the new ones.
struct Gallery {
    std::map<std::string, std::string> skins = {};  // weapon -> the arsenal skin of the last column
    std::set<std::string> remastered = {};          // models with a remastered version; the others leave that place empty, and say so
    std::set<std::string> fresh = {};               // models with a new version, likewise
    bool vwep = false;                              // the player shows the weapons in his hands too, one after the other
};
std::vector<SceneEntity> galleryEntities(double t, const Gallery& g);
std::vector<GalleryLabel> galleryLabels(const Gallery& g, bool english);

}  // namespace qw

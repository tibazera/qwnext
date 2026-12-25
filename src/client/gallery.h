// The model gallery (map galeria, made by tools/gallery_map.py): every model we have remade, in a hall one can walk in,
// with Quake's, ours and an arsenal skin side by side. The server knows nothing of them: the client adds them to the scene.
#pragma once
#include <map>
#include <string>
#include <vector>

#include "client/scene.h"

namespace qw {

inline constexpr const char* kGalleryMap = "maps/galeria.bsp";

struct GalleryLabel {
    std::string text;
    float at[3];
};
// skins: weapon -> the arsenal skin of the third column, where there is one.
std::vector<SceneEntity> galleryEntities(double t, const std::map<std::string, std::string>& skins);
std::vector<GalleryLabel> galleryLabels(const std::map<std::string, std::string>& skins, bool english);

}  // namespace qw

// The model gallery (map museum, made by tools/gallery_map.py): every model we have remade, in a hall one can walk in,
// with Quake's, the remastered, the new one and an arsenal skin side by side. The server knows nothing of them: the client adds them to the scene.
#pragma once
#include <functional>
#include <map>
#include <set>
#include <string>
#include <vector>

#include "client/scene.h"

namespace qw {

inline constexpr const char* kGalleryMap = "maps/museum.bsp";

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
// The museum is where one chooses: the piece the player looks at from near, and the line that puts it in the game.
struct GalleryPiece {
    std::string model;  // progs/s_spike.mdl
    int art = kArtQuake;
    float at[3];        // its middle
    const char *name = "", *english = "";  // of the thing itself, the same for all its looks
};
std::vector<GalleryPiece> galleryPieces(const Gallery& g);
int galleryLook(const std::vector<GalleryPiece>& pieces, const float eye[3], const float forward[3]);  // which of them, -1 = none
std::string galleryArt(const GalleryPiece& p, const Gallery& g, bool english);  // "Quake", "Remastered", "New" or the arsenal skin
std::string galleryCommand(const GalleryPiece& p, const Gallery& g);
// inUse: whether that column of that model is what the game shows now.
std::vector<GalleryLabel> galleryLabels(const Gallery& g, bool english, const std::function<bool(const GalleryPiece&)>& inUse = {});

}  // namespace qw

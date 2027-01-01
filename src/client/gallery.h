// The museum (map museum, made by tools/museum_map.py): every model we have remade hangs on racks, an area for each kind
// of thing. Every rack has the same five columns: Quake's, its remaster, nQuake, camQuake, QWNext; the arsenal's skins under them. Shooting a
// piece puts it in the game. The server knows nothing of them: the map says where the racks are, the client fills them.
#pragma once
#include <functional>
#include <map>
#include <set>
#include <string>
#include <vector>

#include "client/arsenal.h"
#include "client/scene.h"
#include "world/bsp.h"

namespace qw {

inline constexpr const char* kGalleryMap = "maps/museum.bsp";
inline constexpr size_t kGallerySkins = 3;  // of a weapon
inline constexpr size_t kGalleryBodies = 6;

// info_null with "rack" (the middle of its foot, facing yaw) or "area" (where its sign floats) in the map.
struct GalleryRack { std::string id; float at[3] = {0, 0, 0}; float yaw = 0; float wide = 400; };  // wide: of its columns
struct Gallery {
    std::vector<GalleryRack> racks = {}, areas = {};
    std::map<std::string, std::vector<WeaponSkin>> skins = {};  // of the arsenal, by weapon; "player": the bodies of r_playermodel
    std::set<std::string> have = {};  // "model|art" of the looks there are; Quake's own is always there
    std::map<std::string, int> same = {};  // of `have`: looks with nothing of their own for that model, and the one that stands in
    Sight sight = {};                 // what is seen from each room
    bool vwep = false;                // the player shows the weapons in his hands too, one after the other
};
void galleryPlaces(const std::string& entities, Gallery& g);  // racks and areas from the entities of the map
std::vector<std::pair<std::string, int>> galleryWanted(const Gallery& g);  // every model and look that would have a place

struct GalleryPiece {
    std::string model;  // progs/s_spike.mdl
    int art = kArtQuake;
    float at[3] = {0, 0, 0};  // its middle
    float yaw = 0;            // of the rack
    int skin = 0;
    float wide = 64;          // its place on the rack
    const char *name = "", *english = "";  // of the thing itself, the same for all its looks
};
std::vector<GalleryPiece> galleryPieces(const Gallery& g);
std::vector<SceneEntity> galleryEntities(double t, const Gallery& g, int aimed = -1, const std::function<bool(const GalleryPiece&)>& inUse = {},
                                         const std::vector<GalleryPiece>* kept = nullptr);  // kept: galleryPieces, when the caller has them
int galleryAim(const std::vector<GalleryPiece>& pieces, const float eye[3], const float forward[3]);  // which one a shot would hit, walls apart; -1 = none
std::string galleryArt(const GalleryPiece& p, const Gallery& g, bool english);  // "Classic", "QWNext", "nQuake" or the name of the skin
std::string galleryCommand(const GalleryPiece& p, const Gallery& g);  // what puts it in the game

struct GalleryLabel {
    std::string text;
    float at[3];
    float reach;       // shown up to here
    const char* look;  // "area", "rack" or ""
    float yaw = 0;     // seen only from its front, if not an area
};
std::vector<GalleryLabel> gallerySigns(const Gallery& g, bool english);  // of the areas and the racks

}  // namespace qw

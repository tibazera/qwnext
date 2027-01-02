// Pictures from texture packs, with ezQuake's names: textures/MAP/NAME, textures/NAME, textures/bmodels/NAME and
// textures/models/MODEL_SKIN, as .tga, .png or .jpg, plus NAME_luma for what glows.
#pragma once
#include <atomic>
#include <functional>
#include <optional>
#include <string>
#include <vector>

#include "fs/vfs.h"
#include "world/bsp.h"
#include "world/picture.h"

namespace qw {

// Runs work(0) .. work(n - 1) on several threads and waits for all. An exception leaves that one undone.
void parallel(size_t n, const std::function<void(size_t)>& work);

// The same picture no wider than this, each pixel the average of those it stands for.
Picture shrink(const Picture& p, uint32_t width);

// The first of `names` (no extension) that exists and decodes, with its luma worked in (glow). Nothing if there is none.
// Where a kind of art is kept, the preferred folder first: 1 remastered ("remaster/"), 2 new ("new/"), 5 faithful ("faithful/"), 6 competitive ("competitive/textures/MAP/"). What lies outside
// both folders is anybody's and stands between them, so a set that is not complete is filled up from the other.
std::vector<std::string> artFolders(int art);
inline std::atomic<uint32_t> pictureLimit{8192};  // gl_max_size: what is larger is halved until it fits
uint32_t textureLimit(int wanted, uint64_t videoMemory);  // no more than a card with that memory holds
std::optional<Picture> loadPicture(const Vfs& vfs, const std::vector<std::string>& names, bool glow = true, bool packed = false);  // packed: may come from TextureCache

// The six pictures of a sky (r_skyname), env/ or gfx/env/ NAMErt, bk, lf, ft, up, dn with or without a _ between, as in
// ezQuake: one size x size after the other, in the order of a cube's faces. Nothing when one is missing. skyNames: what there is.
struct Skybox { uint32_t size = 0; std::vector<uint8_t> faces; };
std::optional<Skybox> loadSkybox(const Vfs& vfs, const std::string& name);
std::vector<std::string> skyNames(const Vfs& vfs);

// The free (GPL) versions of id's maps come with textures of a single colour. Each such one takes the pixels of the texture of
// the same name and size in `from`; how many did.
size_t borrowTextures(std::vector<WorldTexture>& textures, const std::vector<WorldTexture>& from);
// The same from the other copies of the map in the Quake folder: a free dm3 in qw/maps hides the one of the player's pak1.pak.
size_t fillBlankTextures(const Vfs& vfs, const std::string& map, std::vector<WorldTexture>& textures);

// Fills WorldTexture::picture from the packs, for the map's own textures and/or those of the pickup BSPs joined to it.
// Sky textures keep the original. Decodes on several threads. Returns how many were found.
// pack: a folder of packFolder, looked at before the rest, whatever world says.
size_t replaceTextures(const Vfs& vfs, const std::string& map, std::vector<WorldTexture>& textures, int world, int items, const std::string& pack = "", bool glow = true,
                       const std::function<void(size_t)>& then = {});  // then: for each texture, replaced or not, on the thread that did it

// The player's own sets of map textures, side by side: textures/packs/MAP/NAME/ or, for any map, textures/packs/all/NAME/.
struct TexturePack { std::string map, name; std::vector<std::string> pictures; };  // pictures: up to two files to show it by
std::vector<TexturePack> texturePacks(const Vfs& vfs);
// The folder to use on a map ("" = none). chosen: r_texturepack_MAP, "off" for none; empty: anyMap, r_texturepack_all.
std::string packFolder(const std::vector<TexturePack>& packs, const std::string& map, const std::string& chosen, const std::string& anyMap);

// The picture that stands for a model with gl_simpleitems, a = its transparency: ours 1 (textures/qwnext/sign_NAME_SKIN), 2 (simple_NAME_SKIN)
// or the player's, 0, named as in ezQuake (textures/models, textures/bmodels, textures); the wanted ones first. Never for
// players and the eyes of an invisible one.
std::optional<Picture> loadSimple(const Vfs& vfs, const std::string& model, int skin, int ours);

// Quake charsets, 16x16 glyphs with real transparency: "original" is the game's own (gfx.wad), the others are the pictures of
// textures/charsets, as in ezQuake. charsetNames: "off", "original" and what there is.
std::vector<std::string> charsetNames(const Vfs& vfs);
std::vector<std::string> pictureNames(const Vfs& vfs, const std::string& folder);  // the pictures of a folder, no extension, 2 before 10
std::optional<Picture> loadCrosshair(const Vfs& vfs, const std::string& name);  // crosshairs/NAME (crosshairimage)
std::optional<Picture> loadCharset(const Vfs& vfs, const std::string& name);

// A picture of gfx.wad by its name (num_0, sbar...), with real transparency and enlarged 8 times without blur; packed: the
// one of textures/wad first, as in ezQuake; folder: another one there, before it.
std::optional<Picture> loadWadPicture(const Vfs& vfs, const std::string& name, bool packed, const std::string& folder = "wad");

// Where a pack keeps the skin of a model: progs/g_rock.mdl, skin 0 -> textures/models/g_rock_0, textures/g_rock_0.
std::vector<std::string> skinNames(const std::string& model, int skin);

}  // namespace qw

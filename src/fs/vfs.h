// Minimal read-only file system: loose files, .pak and .pk3 archives under basedir/<gamedir>, basedir/qw and basedir/id1.
#pragma once
#include <cstdint>
#include <filesystem>
#include <optional>
#include <string>
#include <unordered_map>
#include <vector>

namespace qw {

// True for a relative path made of safe components (no "..", no absolute path, no drive or backslash).
bool safeRelativePath(const std::string& p);

// True if the real (symlink-resolved) path of p stays inside root.
bool insideRoot(const std::filesystem::path& root, const std::filesystem::path& p);

// dir/name, or the entry of dir that differs from it only in upper and lower case (Steam and the CD have Id1/PAK0.PAK).
std::filesystem::path anyCase(const std::filesystem::path& dir, const std::string& name);

// What is ours in the Quake folder: textures, models, configs. Searched after the mod of the server and before qw.
inline constexpr const char* kOwnFolder = "qwnext";

// Optional archives use the same ZIP reader as .pk3 packs; each is pinned by size and SHA-256.
inline constexpr const char* kArtFolder = "arte-v2";
struct ArtPack { const char* name; uintmax_t size; const char* sha256; };
inline constexpr ArtPack kArtPacks[] = {
    {"qwnext-arte.zip", 767822623, "13e714942697833b7b773a2a7aa889e4e0c9c226e17b492a1be248d0ebd02dfc"},
    {"qwnext-texturas.zip", 1802566933, "957a85a4358e455c7e09b2f69bb17d7b0bb96cfef847bc3ec969b290f608f523"},
    {"qwnext-complementos-r1.zip", 868330197, "0fd39f453b9a7c56a793797d296fc4652ffa5bb3b9f8276a65019e8c0c41f110"},
};
bool artInstalled(const std::filesystem::path& own);

class Vfs {
public:
    Vfs(std::string basedir, std::string gamedir);  // basedir is UTF-8 (non-ASCII folders work on Windows too)
    // The .pk3 files (texture and model packs) come last, so they only add what is missing; packs = they come first.
    // copy: 0 is the file the game uses, 1 the next one of the same name behind it (loose and .pak files only), and so on.
    std::optional<std::vector<uint8_t>> read(const std::string& path, bool packs = false, int copy = 0) const;
    std::optional<std::vector<uint8_t>> readArt(const std::string& path) const;
    // Names of the folders (or files) in dir: loose, in .pak and in .pk3 files, lower case, once each.
    std::vector<std::string> folders(const std::string& dir, bool files = false) const;

private:
    struct PakEntry { std::string name; uint32_t pos, len; };
    struct Source { std::filesystem::path dir, pakFile; std::vector<PakEntry> entries; };
    // Search order as in Quake: per game dir, highest pak first, then loose files.
    std::vector<Source> sources_;
    struct ZipEntry { uint32_t file, header, packed, size; bool deflated, art; };  // file: index into zips_
    std::vector<std::filesystem::path> zips_;
    std::unordered_map<std::string, ZipEntry> zipEntries_;  // lower-case path; the first archive in search order keeps a name
    void addZip(const std::filesystem::path& file, bool art = false);
    std::optional<std::vector<uint8_t>> readZip(const std::string& lowerPath, bool artOnly = false) const;
    std::filesystem::path base_;  // from UTF-8. Every file opened must resolve inside it, or inside id1, qw or qwnext wherever the player linked those
};

struct MapChecksums { uint32_t checksum = 0, checksum2 = 0; };

// A BSP the engine can load: version 29 (Quake), 30 (Half-Life, HLBSP) or BSP2/2PSB,
// with all 15 lumps inside the file.
bool validBsp(const std::vector<uint8_t>& bsp);

// Map checksums as computed by the server (all lumps but entities; checksum2 also skips vis, leafs, nodes).
std::optional<MapChecksums> mapChecksums(const std::vector<uint8_t>& bsp);

// What a client sends in "prespawn", as ezQuake does (Com_TranslateMapChecksum): checksum2, so a map vised again
// (see-through water) still matches, with the free GPL versions of the id maps counting as the originals.
uint32_t clientMapChecksum(const std::string& map, uint32_t checksum2);

}  // namespace qw

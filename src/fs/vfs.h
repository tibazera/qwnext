// Minimal read-only file system: loose files and .pak archives under basedir/<gamedir> and basedir/id1.
// ponytail: no .pk3 (zip) support yet; add when a map only exists inside a pk3.
#pragma once
#include <cstdint>
#include <filesystem>
#include <optional>
#include <string>
#include <vector>

namespace qw {

// True for a relative path made of safe components (no "..", no absolute path, no drive or backslash).
bool safeRelativePath(const std::string& p);

// True if the real (symlink-resolved) path of p stays inside root.
bool insideRoot(const std::filesystem::path& root, const std::filesystem::path& p);

class Vfs {
public:
    Vfs(std::string basedir, std::string gamedir);  // basedir is UTF-8 (non-ASCII folders work on Windows too)
    std::optional<std::vector<uint8_t>> read(const std::string& path) const;

private:
    struct PakEntry { std::string name; uint32_t pos, len; };
    struct Source { std::filesystem::path dir, pakFile; std::vector<PakEntry> entries; };
    // Search order as in Quake: per game dir, highest pak first, then loose files.
    std::vector<Source> sources_;
    std::filesystem::path base_;  // every file opened must resolve inside it (no symlink escapes); from UTF-8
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

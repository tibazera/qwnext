// Minimal read-only file system: loose files and .pak archives under basedir/<gamedir> and basedir/id1.
// ponytail: no .pk3 (zip) support yet; add when a map only exists inside a pk3.
#pragma once
#include <cstdint>
#include <optional>
#include <string>
#include <vector>

namespace qw {

class Vfs {
public:
    Vfs(std::string basedir, std::string gamedir);
    std::optional<std::vector<uint8_t>> read(const std::string& path) const;

private:
    struct PakEntry { std::string name; uint32_t pos, len; };
    struct Pak { std::string file; std::vector<PakEntry> entries; };
    std::vector<std::string> dirs_;
    std::vector<Pak> paks_;
};

struct MapChecksums { uint32_t checksum = 0, checksum2 = 0; };

// Map checksums as computed by the server (all lumps but entities; checksum2 also skips vis, leafs, nodes).
std::optional<MapChecksums> mapChecksums(const std::vector<uint8_t>& bsp);

}  // namespace qw

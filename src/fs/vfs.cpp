#include "fs/vfs.h"

#include <algorithm>
#include <cstring>
#include <filesystem>
#include <fstream>

#include "proto/checksum.h"

namespace qw {
namespace fs = std::filesystem;

namespace {
uint32_t le32(const uint8_t* p) { return p[0] | p[1] << 8 | p[2] << 16 | static_cast<uint32_t>(p[3]) << 24; }

std::optional<std::vector<uint8_t>> slurp(const std::string& file, uint32_t pos = 0, int64_t len = -1) {
    std::ifstream f(file, std::ios::binary);
    if (!f) return std::nullopt;
    if (len < 0) {
        f.seekg(0, std::ios::end);
        len = f.tellg();
    }
    std::vector<uint8_t> out(static_cast<size_t>(len));
    f.seekg(pos);
    f.read(reinterpret_cast<char*>(out.data()), len);
    if (f.gcount() != len) return std::nullopt;
    return out;
}

std::string lower(std::string s) {
    std::transform(s.begin(), s.end(), s.begin(), [](unsigned char c) { return std::tolower(c); });
    return s;
}
}  // namespace

Vfs::Vfs(std::string basedir, std::string gamedir) {
    std::vector<std::string> games;
    if (!gamedir.empty() && gamedir != "id1") games.push_back(gamedir);
    games.push_back("qw");
    games.push_back("id1");
    for (auto& g : games) {
        fs::path d = fs::path(basedir) / g;
        if (!fs::is_directory(d)) continue;
        dirs_.push_back(d.string());
        for (int i = 0; i < 100; ++i) {
            fs::path pak = d / ("pak" + std::to_string(i) + ".pak");
            auto hdr = slurp(pak.string(), 0, 12);
            if (!hdr) break;
            if (std::memcmp(hdr->data(), "PACK", 4) != 0) continue;
            uint32_t dirofs = le32(hdr->data() + 4), dirlen = le32(hdr->data() + 8);
            auto dir = slurp(pak.string(), dirofs, dirlen);
            if (!dir) continue;
            Pak p{pak.string(), {}};
            for (size_t o = 0; o + 64 <= dir->size(); o += 64) {
                std::string name(reinterpret_cast<const char*>(dir->data() + o), strnlen(reinterpret_cast<const char*>(dir->data() + o), 56));
                p.entries.push_back({lower(name), le32(dir->data() + o + 56), le32(dir->data() + o + 60)});
            }
            paks_.push_back(std::move(p));
        }
    }
}

std::optional<std::vector<uint8_t>> Vfs::read(const std::string& path) const {
    if (path.find("..") != std::string::npos) return std::nullopt;
    for (auto& d : dirs_) {
        fs::path f = fs::path(d) / path;
        if (fs::is_regular_file(f)) return slurp(f.string());
    }
    std::string want = lower(path);
    for (auto& p : paks_)
        for (auto& e : p.entries)
            if (e.name == want) return slurp(p.file, e.pos, e.len);
    return std::nullopt;
}

std::optional<MapChecksums> mapChecksums(const std::vector<uint8_t>& bsp) {
    constexpr int kLumps = 15, kEntities = 0, kVisibility = 4, kNodes = 5, kLeafs = 10;
    if (bsp.size() < 4 + kLumps * 8) return std::nullopt;
    MapChecksums c;
    for (int i = 0; i < kLumps; ++i) {
        if (i == kEntities) continue;
        uint32_t ofs = le32(bsp.data() + 4 + i * 8), len = le32(bsp.data() + 8 + i * 8);
        if (ofs > bsp.size() || len > bsp.size() - ofs) return std::nullopt;
        uint32_t v = blockChecksum(bsp.data() + ofs, len);
        c.checksum ^= v;
        if (i == kVisibility || i == kLeafs || i == kNodes) continue;
        c.checksum2 ^= v;
    }
    return c;
}

}  // namespace qw

#include "fs/vfs.h"
#include "demo/qwd.h"  // utf8Path

#include <algorithm>
#include <cstring>
#include <filesystem>
#include <fstream>

#include "proto/checksum.h"

namespace qw {
namespace fs = std::filesystem;

namespace {
uint32_t le32(const uint8_t* p) { return p[0] | p[1] << 8 | p[2] << 16 | static_cast<uint32_t>(p[3]) << 24; }

std::optional<std::vector<uint8_t>> slurp(const fs::path& file, uint32_t pos = 0, int64_t len = -1) {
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

bool safeRelativePath(const std::string& p) {
    if (p.empty() || p[0] == '/' || p.find('\\') != std::string::npos || p.find(':') != std::string::npos) return false;
    size_t start = 0;
    while (start <= p.size()) {
        size_t e = p.find('/', start);
        std::string part = p.substr(start, e == std::string::npos ? std::string::npos : e - start);
        if (part.empty() || part == "." || part == "..") return false;
        if (e == std::string::npos) break;
        start = e + 1;
    }
    return true;
}

bool insideRoot(const fs::path& root, const fs::path& p) {
    std::error_code ec;
    auto r = fs::weakly_canonical(root, ec);
    if (ec) return false;
    auto c = fs::weakly_canonical(p, ec);
    if (ec) return false;
    auto rel = c.lexically_relative(r);
    return !rel.empty() && *rel.begin() != "..";
}
namespace {
bool inside(const fs::path& root, const fs::path& p) { return insideRoot(root, p); }
}  // namespace

Vfs::Vfs(std::string basedir, std::string gamedir) : base_(utf8Path(basedir)) {
    std::vector<std::string> games;
    // The server names the game dir: accept only a single safe component.
    if (!gamedir.empty() && gamedir != "id1" && gamedir != "qw" && safeRelativePath(gamedir) &&
        gamedir.find('/') == std::string::npos)
        games.push_back(gamedir);
    games.push_back("qw");
    games.push_back("id1");
    for (auto& g : games) {
        fs::path d = base_ / g;
        if (!inside(base_, d)) continue;
        if (!fs::is_directory(d)) {  // may appear later (a map download creates it): loose files only
            sources_.push_back({d, {}, {}});
            continue;
        }
        std::vector<Source> paks;
        for (int i = 0; i < 100; ++i) {
            fs::path pak = d / ("pak" + std::to_string(i) + ".pak");
            std::error_code ec;
            auto fileSize = fs::file_size(pak, ec);
            if (ec) break;
            if (!inside(base_, pak)) continue;
            auto hdr = slurp(pak, 0, 12);
            if (!hdr || std::memcmp(hdr->data(), "PACK", 4) != 0) continue;
            uint32_t dirofs = le32(hdr->data() + 4), dirlen = le32(hdr->data() + 8);
            if (dirofs > fileSize || dirlen > fileSize - dirofs || dirlen % 64) continue;
            auto dir = slurp(pak, dirofs, dirlen);
            if (!dir) continue;
            Source src{{}, pak, {}};
            for (size_t o = 0; o + 64 <= dir->size(); o += 64) {
                std::string name(reinterpret_cast<const char*>(dir->data() + o), strnlen(reinterpret_cast<const char*>(dir->data() + o), 56));
                uint32_t pos = le32(dir->data() + o + 56), len = le32(dir->data() + o + 60);
                if (pos > fileSize || len > fileSize - pos) continue;
                src.entries.push_back({lower(name), pos, len});
            }
            paks.push_back(std::move(src));
        }
        for (auto it = paks.rbegin(); it != paks.rend(); ++it) sources_.push_back(std::move(*it));
        sources_.push_back({d, {}, {}});
    }
}

std::optional<std::vector<uint8_t>> Vfs::read(const std::string& path) const {
    if (!safeRelativePath(path)) return std::nullopt;
    std::string want = lower(path);
    for (auto& src : sources_) {
        if (src.pakFile.empty()) {
            fs::path f = src.dir / utf8Path(path);
            if (fs::is_regular_file(f) && inside(base_, f)) return slurp(f);
            continue;
        }
        for (auto& e : src.entries)
            if (e.name == want) return slurp(src.pakFile, e.pos, e.len);
    }
    return std::nullopt;
}

bool validBsp(const std::vector<uint8_t>& bsp) {
    constexpr int kLumps = 15;
    if (bsp.size() < 4 + kLumps * 8) return false;
    uint32_t version = le32(bsp.data());
    bool known = version == 29 || version == 30 || std::memcmp(bsp.data(), "BSP2", 4) == 0 ||
                 std::memcmp(bsp.data(), "2PSB", 4) == 0;
    if (!known) return false;
    for (int i = 0; i < kLumps; ++i) {
        uint32_t ofs = le32(bsp.data() + 4 + i * 8), len = le32(bsp.data() + 8 + i * 8);
        if (ofs > bsp.size() || len > bsp.size() - ofs) return false;
    }
    return true;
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

uint32_t clientMapChecksum(const std::string& map, uint32_t checksum2) {
    static constexpr struct { const char* map; uint32_t original, gpl; } kGpl[] = {
        {"maps/dm1.bsp", 0xc5c7dab3, 0x7d37618e}, {"maps/dm2.bsp", 0x65f63634, 0x7b337440},
        {"maps/dm3.bsp", 0x15e20df8, 0x912781ae}, {"maps/dm4.bsp", 0x9c6fe4bf, 0xc374df89},
        {"maps/dm5.bsp", 0xb02d48fd, 0x77ca7ce5}, {"maps/dm6.bsp", 0x5208da2b, 0x200c8b5d},
        {"maps/end.bsp", 0xbbd4b4a5, 0xf89b12ae}, {"maps/end.bsp", 0xbbd4b4a5, 0x924f4d33},
        {"maps/e2m2.bsp", 0xaf961d4d, 0xa23126c5}};
    for (const auto& e : kGpl)
        if (map == e.map && checksum2 == e.gpl) return e.original;
    return checksum2;
}

}  // namespace qw

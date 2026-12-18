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

Vfs::Vfs(std::string basedir, std::string gamedir) : base_(basedir) {
    std::vector<std::string> games;
    // The server names the game dir: accept only a single safe component.
    if (!gamedir.empty() && gamedir != "id1" && gamedir != "qw" && safeRelativePath(gamedir) &&
        gamedir.find('/') == std::string::npos)
        games.push_back(gamedir);
    games.push_back("qw");
    games.push_back("id1");
    for (auto& g : games) {
        fs::path d = fs::path(basedir) / g;
        if (!inside(base_, d)) continue;
        if (!fs::is_directory(d)) {  // may appear later (a map download creates it): loose files only
            sources_.push_back({d.string(), "", {}});
            continue;
        }
        std::vector<Source> paks;
        for (int i = 0; i < 100; ++i) {
            fs::path pak = d / ("pak" + std::to_string(i) + ".pak");
            std::error_code ec;
            auto fileSize = fs::file_size(pak, ec);
            if (ec) break;
            if (!inside(base_, pak)) continue;
            auto hdr = slurp(pak.string(), 0, 12);
            if (!hdr || std::memcmp(hdr->data(), "PACK", 4) != 0) continue;
            uint32_t dirofs = le32(hdr->data() + 4), dirlen = le32(hdr->data() + 8);
            if (dirofs > fileSize || dirlen > fileSize - dirofs || dirlen % 64) continue;
            auto dir = slurp(pak.string(), dirofs, dirlen);
            if (!dir) continue;
            Source src{"", pak.string(), {}};
            for (size_t o = 0; o + 64 <= dir->size(); o += 64) {
                std::string name(reinterpret_cast<const char*>(dir->data() + o), strnlen(reinterpret_cast<const char*>(dir->data() + o), 56));
                uint32_t pos = le32(dir->data() + o + 56), len = le32(dir->data() + o + 60);
                if (pos > fileSize || len > fileSize - pos) continue;
                src.entries.push_back({lower(name), pos, len});
            }
            paks.push_back(std::move(src));
        }
        for (auto it = paks.rbegin(); it != paks.rend(); ++it) sources_.push_back(std::move(*it));
        sources_.push_back({d.string(), "", {}});
    }
}

std::optional<std::vector<uint8_t>> Vfs::read(const std::string& path) const {
    if (!safeRelativePath(path)) return std::nullopt;
    std::string want = lower(path);
    for (auto& src : sources_) {
        if (src.pakFile.empty()) {
            fs::path f = fs::path(src.dir) / path;
            if (fs::is_regular_file(f) && inside(base_, f)) return slurp(f.string());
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

}  // namespace qw

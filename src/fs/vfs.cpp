#include "fs/vfs.h"
#include "demo/qwd.h"  // utf8Path

#include <algorithm>
#include <cstring>
#include <filesystem>
#include <fstream>

#include <stb_image.h>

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
fs::path anyCase(const fs::path& dir, const std::string& name) {
    const fs::path exact = dir / utf8Path(name);
    std::error_code ec;
    if (fs::exists(exact, ec)) return exact;
    const std::string want = lower(name);
    for (fs::directory_iterator it(dir, ec), end; !ec && it != end; it.increment(ec)) {
        const auto n = it->path().filename().u8string();
        if (lower(std::string(n.begin(), n.end())) == want) return it->path();
    }
    return exact;
}
namespace {
bool inside(const fs::path& root, const fs::path& p) { return insideRoot(root, p); }
}  // namespace

bool artInstalled(const fs::path& own) {
    std::error_code ec;
    for (const ArtPack& pack : kArtPacks)
        if (fs::file_size(own / kArtFolder / pack.name, ec) != pack.size || ec) return false;
    return true;
}

Vfs::Vfs(std::string basedir, std::string gamedir) : base_(utf8Path(basedir)) {
    std::vector<std::string> games;
    // The server names the game dir: accept only a single safe component.
    if (!gamedir.empty() && gamedir != "id1" && gamedir != "qw" && gamedir != kOwnFolder && safeRelativePath(gamedir) &&
        gamedir.find('/') == std::string::npos)
        games.push_back(gamedir);
    games.push_back(kOwnFolder);
    games.push_back("qw");
    games.push_back("id1");
    for (auto& g : games) {
        // The server names the mod's folder; id1, qw and ours are the player's, who may have linked them or their packs from
        // elsewhere (id1 of Steam). Nothing that a server sends can make a link.
        const bool own = g == "id1" || g == "qw" || g == kOwnFolder;
        const fs::path d = own ? anyCase(base_, g) : base_ / g;
        if (!own && !inside(base_, d)) continue;
        if (!fs::is_directory(d)) {  // may appear later (a map download creates it): loose files only
            sources_.push_back({d, {}, {}});
            continue;
        }
        std::vector<Source> paks;
        for (int i = 0; i < 100; ++i) {
            const fs::path pak = anyCase(d, "pak" + std::to_string(i) + ".pak");
            std::error_code ec;
            auto fileSize = fs::file_size(pak, ec);
            if (ec) break;
            if (!own && !inside(base_, pak)) continue;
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
        std::vector<fs::path> zips;
        std::error_code ec;
        for (fs::directory_iterator it(d, ec), end; !ec && it != end; it.increment(ec))
            if (lower(it->path().extension().string()) == ".pk3" && (own || inside(base_, it->path()))) zips.push_back(it->path());
        std::sort(zips.rbegin(), zips.rend());  // the last name wins, as in Quake 3 and ezQuake
        for (const fs::path& z : zips) addZip(z);
    }
    const auto own = anyCase(base_, kOwnFolder);
    for (const ArtPack& pack : kArtPacks) {
        std::error_code ec;
        const fs::path file = own / kArtFolder / pack.name;
        if (fs::file_size(file, ec) == pack.size && !ec) addZip(file, true);
    }
}

// The central directory of a zip archive. ponytail: no zip64 and no encryption, which no .pk3 uses, and no pak.lst: every
// .pk3 of the folder counts, in the order of the names.
void Vfs::addZip(const fs::path& file, bool art) {
    std::error_code ec;
    const auto fileSize = fs::file_size(file, ec);
    if (ec || fileSize < 22 || fileSize > UINT32_MAX) return;
    const uint32_t tailLen = static_cast<uint32_t>(std::min<uintmax_t>(fileSize, 22 + 65535)), tailPos = static_cast<uint32_t>(fileSize) - tailLen;
    const auto tail = slurp(file, tailPos, tailLen);
    if (!tail) return;
    size_t e = tail->size() - 22;  // the end record sits before a comment of up to 64 KB
    while (e > 0 && le32(&(*tail)[e]) != 0x06054b50) e--;
    if (le32(&(*tail)[e]) != 0x06054b50) return;
    const uint32_t dirLen = le32(&(*tail)[e + 12]), dirPos = le32(&(*tail)[e + 16]);
    constexpr uint32_t kMaxEntry = 256u << 20;
    if (dirPos > fileSize || dirLen > fileSize - dirPos) return;
    const auto dir = slurp(file, dirPos, dirLen);
    if (!dir) return;
    zips_.push_back(file);
    auto le16 = [&](size_t p) { return static_cast<uint32_t>((*dir)[p] | (*dir)[p + 1] << 8); };
    for (size_t p = 0; p + 46 <= dir->size() && le32(&(*dir)[p]) == 0x02014b50;) {
        const uint32_t flags = le16(p + 8), method = le16(p + 10), packed = le32(&(*dir)[p + 20]), size = le32(&(*dir)[p + 24]);
        const size_t nameLen = le16(p + 28), next = p + 46 + nameLen + le16(p + 30) + le16(p + 32);
        if (p + 46 + nameLen > dir->size()) break;
        std::string name(reinterpret_cast<const char*>(&(*dir)[p + 46]), nameLen);
        if (art) {
            if (!name.starts_with("qwnext/") || !safeRelativePath(name.substr(7))) { p = next; continue; }
            name.erase(0, 7);
        }
        const uint32_t header = le32(&(*dir)[p + 42]);
        if (!(flags & 1) && (method == 0 ? packed == size : method == 8) && size <= kMaxEntry && packed <= kMaxEntry && header < fileSize && packed < fileSize - header)
            zipEntries_.try_emplace(lower(std::move(name)), ZipEntry{static_cast<uint32_t>(zips_.size() - 1), header, packed, size, method == 8, art});
        p = next;
    }
}

std::optional<std::vector<uint8_t>> Vfs::readZip(const std::string& lowerPath, bool artOnly) const {
    const auto it = zipEntries_.find(lowerPath);
    if (it == zipEntries_.end()) return std::nullopt;
    const ZipEntry& z = it->second;
    if (artOnly && !z.art) return std::nullopt;
    const auto local = slurp(zips_[z.file], z.header, 30);  // its name and extra field may differ in length from the directory's
    if (!local || le32(local->data()) != 0x04034b50) return std::nullopt;
    const uint32_t skip = 30 + ((*local)[26] | (*local)[27] << 8) + ((*local)[28] | (*local)[29] << 8);
    auto data = slurp(zips_[z.file], z.header + skip, z.packed);
    if (!data || !z.deflated) return data;
    std::vector<uint8_t> out(z.size);
    if (stbi_zlib_decode_noheader_buffer(reinterpret_cast<char*>(out.data()), static_cast<int>(z.size), reinterpret_cast<const char*>(data->data()),
                                         static_cast<int>(z.packed)) != static_cast<int>(z.size))
        return std::nullopt;
    return out;
}

std::optional<std::vector<uint8_t>> Vfs::readArt(const std::string& path) const {
    return safeRelativePath(path) ? readZip(lower(path), true) : std::nullopt;
}

std::optional<std::vector<uint8_t>> Vfs::read(const std::string& path, bool packs, int copy) const {
    if (!safeRelativePath(path)) return std::nullopt;
    std::string want = lower(path);
    if (packs) {
        const auto it = zipEntries_.find(want);
        if (it != zipEntries_.end() && !it->second.art)
            if (auto z = readZip(want)) return z;
    }
    for (auto& src : sources_) {
        if (src.pakFile.empty()) {
            fs::path f = src.dir / utf8Path(path);
            if (std::error_code ec; fs::is_regular_file(f, ec) && (inside(base_, f) || inside(src.dir, f)) && copy-- <= 0) return slurp(f);
            continue;
        }
        for (auto& e : src.entries)
            if (e.name == want && copy-- <= 0) return slurp(src.pakFile, e.pos, e.len);
    }
    return copy > 0 ? std::nullopt : readZip(want, packs);
}

std::vector<std::string> Vfs::folders(const std::string& dir, bool files) const {
    std::vector<std::string> out;
    if (!safeRelativePath(dir)) return out;
    for (const Source& src : sources_) {
        if (!src.pakFile.empty()) continue;
        const fs::path root = src.dir / utf8Path(dir);
        std::error_code ec;
        if (!inside(base_, root) && !inside(src.dir, root)) continue;
        for (fs::directory_iterator it(root, ec), end; !ec && it != end; it.increment(ec)) {
            std::error_code bad;
            const auto name = it->path().filename().u8string();
            if (files ? it->is_regular_file(bad) : it->is_directory(bad)) out.push_back(lower(std::string(name.begin(), name.end())));
        }
    }
    const std::string start = lower(dir) + "/";
    const auto packed = [&](const std::string& name) {
        if (!name.starts_with(start) || name.size() <= start.size()) return;
        if (const size_t slash = name.find('/', start.size()); (slash == std::string::npos) == files) out.push_back(name.substr(start.size(), slash - start.size()));
    };
    for (const Source& src : sources_)
        for (const PakEntry& e : src.entries) packed(lower(e.name));
    for (const auto& [name, entry] : zipEntries_) packed(name);
    std::sort(out.begin(), out.end());
    out.erase(std::unique(out.begin(), out.end()), out.end());
    return out;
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

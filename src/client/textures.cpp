#include "client/textures.h"

#include <algorithm>
#include <array>
#include <atomic>
#include <cstring>
#include <exception>
#include <thread>

#include <stb_image.h>

#include "client/script.h"  // lowerName
#include "client/texcache.h"
#include "render/sky.h"  // isSky

namespace qw {

namespace {
std::optional<std::pair<int, int>> sizeOf(const std::vector<uint8_t>& bytes) {
    int w = 0, h = 0, n = 0;
    if (!stbi_info_from_memory(bytes.data(), static_cast<int>(bytes.size()), &w, &h, &n) || w < 1 || h < 1 || w > 8192 || h > 8192) return std::nullopt;
    return std::pair(w, h);
}
std::optional<Picture> decode(const std::vector<uint8_t>& bytes) {
    int w = 0, h = 0, n = 0;
    stbi_uc* px = sizeOf(bytes) ? stbi_load_from_memory(bytes.data(), static_cast<int>(bytes.size()), &w, &h, &n, 4) : nullptr;
    if (!px) return std::nullopt;
    Picture p{static_cast<uint32_t>(w), static_cast<uint32_t>(h), {px, px + static_cast<size_t>(w) * h * 4}};
    stbi_image_free(px);
    return p;
}
std::optional<Picture> decode(const Vfs& vfs, const std::string& name) {
    for (const char* ext : {".tga", ".png", ".jpg"})
        if (const auto bytes = vfs.read(name + ext, true))
            if (auto p = decode(*bytes)) return p;
    return std::nullopt;
}
TextureCache::Bytes fileOf(const Vfs& vfs, const std::string& name) {
    for (const char* ext : {".tga", ".png", ".jpg"})
        if (auto bytes = vfs.read(name + ext, true); bytes && sizeOf(*bytes)) return std::make_shared<const std::vector<uint8_t>>(std::move(*bytes));
    return nullptr;
}
}  // namespace

Picture halved(const Picture& from) {
    Picture p{from.w / 2, from.h / 2, {}};
    p.rgba.resize(size_t{p.w} * p.h * 4);
    for (size_t y = 0; y < p.h; y++) {
        const uint8_t *a = &from.rgba[2 * y * from.w * 4], *b = a + size_t{from.w} * 4;
        for (size_t i = 0; i < size_t{p.w} * 4; i++) {
            const size_t at = i / 4 * 8 + i % 4;
            p.rgba[y * p.w * 4 + i] = static_cast<uint8_t>((a[at] + a[at + 4] + b[at] + b[at + 4] + 2) / 4);
        }
    }
    return p;
}

void parallel(size_t n, const std::function<void(size_t)>& work) {
    std::atomic<size_t> next{0};
    auto run = [&] {
        for (size_t i; (i = next++) < n;) try { work(i); } catch (const std::exception&) {}
    };
    std::vector<std::thread> pool;
    for (size_t t = std::min<size_t>({16, n, std::max(1u, std::thread::hardware_concurrency())}); t > 1; t--) pool.emplace_back(run);
    run();
    for (std::thread& t : pool) t.join();
}

uint32_t textureLimit(int wanted, uint64_t videoMemory) {  // dm3 in the new art takes 2.5 GB at 2048, 1.1 GB at 1024
    const uint64_t gb = 1ull << 30;
    return std::min(static_cast<uint32_t>(std::clamp(wanted, 16, 8192)), videoMemory < 3 * gb ? 512u : videoMemory < 11 * gb / 2 ? 1024u : 8192u);
}

std::vector<std::string> artFolders(int art) {
    if (art == 3) return {"nquake/"};
    if (art == 4) return {"camquake/", "nquake/"};  // it was made over nQuake: what it lacks is there
    if (art == 5) return {"faithful/"};  // pictures only: the models are the game's own
    if (art == 2) return {"new/"};
    if (art == 6) return {"competitive/", "remaster/", ""};  // of a few maps, each in its own folder; the others keep ours
    return {"remaster/", ""};
}

Picture shrink(const Picture& p, uint32_t width) {
    if (!p.w || !p.h || p.w <= width) return p;
    Picture out{std::max(width, 1u), std::max(static_cast<uint32_t>(uint64_t{p.h} * width / p.w), 1u), {}};
    out.rgba.reserve(size_t{out.w} * out.h * 4);
    for (uint32_t y = 0; y < out.h; y++)
        for (uint32_t x = 0; x < out.w; x++) {
            const uint32_t x0 = x * p.w / out.w, x1 = (x + 1) * p.w / out.w, y0 = y * p.h / out.h, y1 = (y + 1) * p.h / out.h;
            uint64_t sum[4] = {};
            for (uint32_t v = y0; v < y1; v++)
                for (uint32_t u = x0; u < x1; u++)
                    for (size_t k = 0; k < 4; k++) sum[k] += p.rgba[(size_t{v} * p.w + u) * 4 + k];
            for (const uint64_t s : sum) out.rgba.push_back(static_cast<uint8_t>(s / (uint64_t{x1 - x0} * (y1 - y0))));
        }
    return out;
}

std::optional<Picture> openPicture(const std::vector<uint8_t>& file, const std::vector<uint8_t>* lumaFile, uint32_t limit) {
        auto p = decode(file);
        if (!p) return p;
        for (size_t i = 3; i < p->rgba.size(); i += 4) p->rgba[i] = 0;
        if (const auto luma = lumaFile ? decode(*lumaFile) : std::nullopt)
            for (uint32_t y = 0; y < p->h; y++)
                for (uint32_t x = 0; x < p->w; x++) {  // ezQuake adds the luma to the lit texture: colour = both, a = the luma's share
                    const uint8_t* l = &luma->rgba[(size_t{y} * luma->h / p->h * luma->w + size_t{x} * luma->w / p->w) * 4];
                    uint8_t* t = &p->rgba[(size_t{y} * p->w + x) * 4];
                    int glow = 0, all = 0;
                    for (int k = 0; k < 3; k++) {
                        const int add = l[k] * l[3] / 255;
                        glow += add;
                        all += t[k] + add;
                        t[k] = static_cast<uint8_t>(std::min(255, t[k] + add));
                    }
                    t[3] = static_cast<uint8_t>(all ? 255 * glow / all : 0);
                }
        while (std::max(p->w, p->h) > limit && std::min(p->w, p->h) > 1) *p = halved(*p);
        return p;
}

std::optional<Picture> loadPicture(const Vfs& vfs, const std::vector<std::string>& names, bool glow, bool packed) {
    for (const std::string& name : names) {
        TextureCache::Source s{fileOf(vfs, name), nullptr, pictureLimit};
        if (!s.file) continue;
        if (glow) s.luma = fileOf(vfs, name + "_luma");
        const auto size = sizeOf(*s.file);
        TextureCache& cache = TextureCache::get();
        const bool keep = packed && cache.on && size->first >= 512 && size->second >= 64;  // a small one opens fast enough
        const uint64_t key = keep ? TextureCache::keyOf(s) : 0;
        if (keep)
            if (auto p = cache.find(key)) return p;
        auto p = openPicture(*s.file, s.luma.get(), s.limit);
        if (!p) continue;
        if (keep) cache.want(key, std::move(s));
        return p;
    }
    return std::nullopt;
}

std::optional<Picture> loadSimple(const Vfs& vfs, const std::string& model, int skin, int ours) {
    const size_t slash = model.find_last_of('/') + 1, dot = model.find_last_of('.');
    if (dot == std::string::npos || dot <= slash) return std::nullopt;
    const std::string stem = model.substr(slash, dot - slash), end = stem + "_" + std::to_string(skin), name = "simple_" + end;
    if (stem == "player" || stem == "eyes") return std::nullopt;
    if (ours == 3) {
        for (const std::string& folder : {std::string("nquake/textures/models/"), std::string("nquake/textures/bmodels/"), std::string("nquake/textures/")})
            if (auto pic = decode(vfs, folder + name)) return pic;
        ours = 0;  // not installed: those of the player's own folders, as in ezQuake, then our signs
    }
    const std::string mine = "textures/qwnext/";
    std::vector<std::string> places = {mine + "sign_" + end, mine + name, (stem.rfind("b_", 0) == 0 ? "textures/bmodels/" : "textures/models/") + name, "textures/" + name};
    if (ours == 2) std::swap(places[0], places[1]);
    if (!ours) std::rotate(places.begin(), places.begin() + 2, places.end());
    for (const std::string& p : places)
        if (auto pic = decode(vfs, p)) return pic;
    return std::nullopt;
}

std::vector<std::string> pictureNames(const Vfs& vfs, const std::string& folder) {
    std::vector<std::string> out;
    for (const std::string& f : vfs.folders(folder, true)) {
        const size_t dot = f.find_last_of('.');
        if (dot != std::string::npos && (f.substr(dot) == ".png" || f.substr(dot) == ".tga" || f.substr(dot) == ".jpg") && f.find(' ') == std::string::npos) out.push_back(f.substr(0, dot));
    }
    std::sort(out.begin(), out.end(), [](const std::string& a, const std::string& b) { return a.size() != b.size() ? a.size() < b.size() : a < b; });  // 2 before 10
    out.erase(std::unique(out.begin(), out.end()), out.end());
    return out;
}

std::optional<Skybox> loadSkybox(const Vfs& vfs, const std::string& name) {
    if (name.empty() || name.find('.') != std::string::npos) return std::nullopt;
    static const char* const kSides[] = {"ft", "bk", "up", "dn", "rt", "lf"};  // a cube's +x -x +y -y +z -z
    std::array<std::optional<Picture>, 6> p;
    parallel(6, [&](size_t i) {
        for (const char* folder : {"env/", "gfx/env/"})
            for (const char* between : {"", "_"})
                if (!p[i]) p[i] = decode(vfs, folder + name + between + kSides[i]);
        while (p[i] && std::min(p[i]->w, p[i]->h) > std::min(2048u, pictureLimit.load())) p[i] = halved(*p[i]);
    });
    Skybox box;
    for (const auto& side : p) {
        if (!side) return std::nullopt;
        box.size = std::max(box.size, std::min(side->w, side->h));
    }
    box.faces.resize(size_t{box.size} * box.size * 4 * 6);
    for (size_t i = 0; i < 6; i++)
        for (uint32_t y = 0; y < box.size; y++)
            for (uint32_t x = 0; x < box.size; x++)  // ponytail: the nearest texel where a side is smaller or not square, which is rare
                std::memcpy(&box.faces[((i * box.size + y) * box.size + x) * 4],
                            &p[i]->rgba[(size_t{y} * p[i]->h / box.size * p[i]->w + size_t{x} * p[i]->w / box.size) * 4], 4);
    return box;
}

std::vector<std::string> skyNames(const Vfs& vfs) {
    std::vector<std::string> out;
    for (const char* folder : {"env", "gfx/env"})
        for (std::string n : pictureNames(vfs, folder)) {
            if (n.size() < 3 || n.compare(n.size() - 2, 2, "up")) continue;
            n.resize(n.size() - (n[n.size() - 3] == '_' ? 3 : 2));
            if (!n.empty()) out.push_back(n);
        }
    std::sort(out.begin(), out.end());
    out.erase(std::unique(out.begin(), out.end()), out.end());
    return out;
}

std::vector<std::string> charsetNames(const Vfs& vfs) {
    std::vector<std::string> out = pictureNames(vfs, "textures/charsets");
    out.insert(out.begin(), {"off", "original"});
    return out;
}

std::optional<Picture> loadCrosshair(const Vfs& vfs, const std::string& name) {
    return name.empty() || name.find("..") != std::string::npos ? std::nullopt : decode(vfs, "crosshairs/" + name);
}

// A picture of the game's own gfx.wad, each pixel zoom x zoom. conchars has no size of its own and 0 as its see-through colour.
static std::optional<Picture> wadPicture(const Vfs& vfs, const std::string& name, size_t zoom) {
    const auto wad = vfs.read("gfx.wad"), pal = vfs.read("gfx/palette.lmp");
    if (!wad || !pal || pal->size() < 768 || wad->size() < 12 || std::memcmp(wad->data(), "WAD2", 4) != 0) return std::nullopt;
    auto le = [&](size_t at) { return static_cast<size_t>((*wad)[at] | (*wad)[at + 1] << 8 | (*wad)[at + 2] << 16) | static_cast<size_t>((*wad)[at + 3]) << 24; };
    const size_t count = le(4), dir = le(8);
    for (size_t i = 0; i < count && dir + (i + 1) * 32 <= wad->size(); i++) {
        const size_t e = dir + i * 32;
        size_t at = le(e), w = 128, h = 128;
        std::string lump(reinterpret_cast<const char*>(&(*wad)[e + 16]), 16);
        lump.resize(std::strlen(lump.c_str()));
        for (char& c : lump) c = static_cast<char>(std::tolower(static_cast<unsigned char>(c)));
        if (lump != name) continue;
        const bool letters = name == "conchars";
        if (!letters) {
            if (at > wad->size() || wad->size() - at < 8) continue;
            w = le(at);
            h = le(at + 4);
            at += 8;
        }
        if (!w || !h || w > 512 || h > 512 || at > wad->size() || wad->size() - at < w * h) continue;
        const size_t pw = w * zoom, ph = h * zoom;
        Picture p{static_cast<uint32_t>(pw), static_cast<uint32_t>(ph), std::vector<uint8_t>(pw * ph * 4)};
        for (size_t t = 0; t < pw * ph; t++)
            if (const uint8_t c = (*wad)[at + t / pw / zoom * w + t % pw / zoom]; c != (letters ? 0 : 255)) {
                std::copy_n(&(*pal)[c * size_t{3}], 3, &p.rgba[t * 4]);
                p.rgba[t * 4 + 3] = 255;
            }
        return p;
    }
    return std::nullopt;
}

std::optional<Picture> loadCharset(const Vfs& vfs, const std::string& name) {
    if (name != "original") {
        auto p = decode(vfs, "textures/charsets/" + name);
        if (!p || p->w < 16 || p->h < 16) return std::nullopt;
        bool solid = true;
        for (size_t i = 3; i < p->rgba.size(); i += 4) solid &= p->rgba[i] == 255;
        for (size_t i = 0; solid && i < p->rgba.size(); i += 4) p->rgba[i + 3] = std::max({p->rgba[i], p->rgba[i + 1], p->rgba[i + 2]});  // drawn on black
        return p;
    }
    return wadPicture(vfs, "conchars", 1);
}

std::optional<Picture> loadWadPicture(const Vfs& vfs, const std::string& name, bool packed, const std::string& folder) {
    if (packed)
        for (const std::string& f : {folder, std::string("wad")})
            if (folder != "hud_remaster" || f == folder)  // what the remade bar lacks is the game's own, never a gun of another shape
                if (auto p = decode(vfs, "textures/" + f + "/" + name)) return p;
    if (name.size() == 7 && name.rfind("digit_", 0) == 0) {  // letters 18 to 27 of conchars
        const auto all = wadPicture(vfs, "conchars", 8);
        if (!all) return std::nullopt;
        const size_t n = 18 + static_cast<size_t>(std::clamp(name[6] - '0', 0, 9)), row = all->w * size_t{4};
        Picture p{64, 64, {}};
        for (size_t y = 0; y < 64; y++) {
            const auto from = all->rgba.begin() + static_cast<std::ptrdiff_t>((n / 16 * 64 + y) * row + n % 16 * 256);
            p.rgba.insert(p.rgba.end(), from, from + 256);
        }
        return p;
    }
    return wadPicture(vfs, name, 8);
}

static bool blank(const WorldTexture& t) {
    return !t.pixels.empty() && std::all_of(t.pixels.begin(), t.pixels.end(), [&](uint8_t p) { return p == t.pixels[0]; });
}

size_t borrowTextures(std::vector<WorldTexture>& textures, const std::vector<WorldTexture>& from) {
    size_t n = 0;
    for (WorldTexture& t : textures) {
        if (!blank(t)) continue;
        const auto it = std::find_if(from.begin(), from.end(), [&](const WorldTexture& o) { return lowerName(o.name) == lowerName(t.name) && o.width == t.width && o.height == t.height && !o.pixels.empty() && !blank(o); });
        if (it != from.end()) t.pixels = it->pixels, n++;
    }
    return n;
}

size_t fillBlankTextures(const Vfs& vfs, const std::string& map, std::vector<WorldTexture>& textures) {
    size_t n = 0;
    for (int copy = 1; copy < 8 && std::any_of(textures.begin(), textures.end(), blank); copy++) {
        const auto bytes = vfs.read(map, false, copy);
        if (!bytes) break;
        if (const auto other = loadBspWorld(*bytes)) n += borrowTextures(textures, other->textures);
    }
    return n;
}

size_t replaceTextures(const Vfs& vfs, const std::string& map, std::vector<WorldTexture>& textures, int world, int items, const std::string& pack, bool glow, const std::function<void(size_t)>& then) {
    const size_t slash = map.find_last_of('/') + 1, dot = map.find_last_of('.');
    const std::string mapName = map.substr(slash, dot == std::string::npos || dot < slash ? std::string::npos : dot - slash);
    std::atomic<size_t> found{0};
    auto one = [&](size_t i) {
        WorldTexture& t = textures[i];
        const int box = t.look ? t.look : items;
        if ((t.name.empty() && t.item) || !(t.item ? box : world || !pack.empty()) || isSky(t.name)) return;
        std::string name = t.name.empty() ? "unnamed_" + std::to_string(i) : t.name;  // some maps have them: by place in the file
        if (name[0] == '*') name[0] = '#';
        std::vector<std::string> names;
        if (!t.item && !pack.empty()) names.push_back(pack + "/" + name);
        if (t.item || world) for (const std::string& folder : artFolders(t.item ? box : world)) {
            names.push_back(folder + (t.item ? "textures/bmodels/" : "textures/" + mapName + "/") + name);
            names.push_back(folder + "textures/" + name);
        }
        if (auto p = loadPicture(vfs, names, glow, name[0] != '{')) {
            t.picture = std::move(*p);
            found++;
        }
    };
    parallel(textures.size(), [&](size_t i) {
        one(i);
        if (then) then(i);
    });
    return found;
}

std::vector<TexturePack> texturePacks(const Vfs& vfs) {
    std::vector<TexturePack> out;
    for (const std::string& map : vfs.folders("textures/packs"))
        for (const std::string& name : vfs.folders("textures/packs/" + map)) {
            if (name == "off" || name.size() > 60 || name.find_first_of("\";$%") != std::string::npos) continue;
            TexturePack p{map, name, {}};
            const std::string folder = "textures/packs/" + map + "/" + name + "/";
            for (const std::string& f : vfs.folders(folder.substr(0, folder.size() - 1), true)) {
                const size_t dot = f.find_last_of('.');
                if (dot == std::string::npos || (f.substr(dot) != ".png" && f.substr(dot) != ".tga" && f.substr(dot) != ".jpg")) continue;
                if (f.compare(0, dot, "preview") == 0) { p.pictures = {folder + f}; break; }
                if (p.pictures.size() < 2 && f.find("_luma.") == std::string::npos) p.pictures.push_back(folder + f);
            }
            if (!p.pictures.empty()) out.push_back(std::move(p));
        }
    return out;
}

std::string packFolder(const std::vector<TexturePack>& packs, const std::string& map, const std::string& chosen, const std::string& anyMap) {
    const std::string& want = chosen.empty() ? anyMap : chosen;
    for (const std::string& where : {map, std::string("all")})
        for (const TexturePack& p : packs)
            if (p.map == where && p.name == want) return "textures/packs/" + where + "/" + p.name;
    return "";
}

std::vector<std::string> skinNames(const std::string& model, int skin) {
    const size_t slash = model.find_last_of('/') + 1;
    const std::string id = model.substr(slash, model.find_last_of('.') - slash) + "_" + std::to_string(skin);
    return {"textures/models/" + id, "textures/" + id};
}

}  // namespace qw

#include "client/textures.h"

#include <algorithm>
#include <atomic>
#include <exception>
#include <thread>

#include <stb_image.h>

#include "render/sky.h"  // isSky

namespace qw {

namespace {
std::optional<Picture> decode(const Vfs& vfs, const std::string& name) {
    for (const char* ext : {".tga", ".png", ".jpg"}) {
        const auto bytes = vfs.read(name + ext, true);
        if (!bytes) continue;
        int w = 0, h = 0, n = 0;
        if (!stbi_info_from_memory(bytes->data(), static_cast<int>(bytes->size()), &w, &h, &n) || w < 1 || h < 1 || w > 8192 || h > 8192) continue;
        stbi_uc* px = stbi_load_from_memory(bytes->data(), static_cast<int>(bytes->size()), &w, &h, &n, 4);
        if (!px) continue;
        Picture p{static_cast<uint32_t>(w), static_cast<uint32_t>(h), {px, px + static_cast<size_t>(w) * h * 4}};
        stbi_image_free(px);
        return p;
    }
    return std::nullopt;
}
}  // namespace

void parallel(size_t n, const std::function<void(size_t)>& work) {
    std::atomic<size_t> next{0};
    auto run = [&] {
        for (size_t i; (i = next++) < n;) try { work(i); } catch (const std::exception&) {}
    };
    std::vector<std::thread> pool;
    for (size_t t = std::min<size_t>({8, n, std::max(1u, std::thread::hardware_concurrency())}); t > 1; t--) pool.emplace_back(run);
    run();
    for (std::thread& t : pool) t.join();
}

std::optional<Picture> loadPicture(const Vfs& vfs, const std::vector<std::string>& names, bool glow) {
    for (const std::string& name : names) {
        auto p = decode(vfs, name);
        if (!p) continue;
        for (size_t i = 3; i < p->rgba.size(); i += 4) p->rgba[i] = 0;
        if (const auto luma = glow ? decode(vfs, name + "_luma") : std::nullopt)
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
        return p;
    }
    return std::nullopt;
}

size_t replaceTextures(const Vfs& vfs, const std::string& map, std::vector<WorldTexture>& textures, bool world, bool items) {
    const size_t slash = map.find_last_of('/') + 1, dot = map.find_last_of('.');
    const std::string mapName = map.substr(slash, dot == std::string::npos || dot < slash ? std::string::npos : dot - slash);
    std::atomic<size_t> found{0};
    parallel(textures.size(), [&](size_t i) {
        WorldTexture& t = textures[i];
        if (t.name.empty() || !(t.item ? items : world) || isSky(t.name)) return;
        std::string name = t.name;
        if (name[0] == '*') name[0] = '#';
        if (auto p = loadPicture(vfs, {(t.item ? "textures/bmodels/" : "textures/" + mapName + "/") + name, "textures/" + name})) {
            t.picture = std::move(*p);
            found++;
        }
    });
    return found;
}

std::vector<std::string> skinNames(const std::string& model, int skin) {
    const size_t slash = model.find_last_of('/') + 1;
    const std::string id = model.substr(slash, model.find_last_of('.') - slash) + "_" + std::to_string(skin);
    return {"textures/models/" + id, "textures/" + id};
}

}  // namespace qw

// Exercise the client loader without linking Vulkan. Include dependencies before exposing test access.
#include <iostream>
#include <span>
#include <chrono>
#include <functional>
#include <algorithm>
#include <array>
#include <tuple>
#include <atomic>
#include <future>
#include <map>
#include <unordered_map>
#include <mutex>
#include <optional>
#include <set>
#include <string>
#include <vector>
#include "client/gallery.h"
#include "client/scene.h"
#include "fs/vfs.h"
#include "render/renderer.h"
#include "world/bsp.h"
#include "world/lightmap.h"
#include "world/mdl.h"

#define private public
#include "client/assets.h"
#undef private
#include "client/assets.cpp"

namespace qw {
Picture platePicture(const std::string&, const std::string&, uint32_t, uint32_t) { return {}; }

// The palette conversion normally lives in the Vulkan translation unit.
std::vector<uint8_t> paletteToRgba(const std::vector<uint8_t>& idx, const std::array<uint8_t, 768>& pal) {
    std::vector<uint8_t> out(idx.size() * 4);
    for (size_t i = 0; i < idx.size(); i++) {
        const uint8_t c = idx[i];
        out[i * 4 + 0] = pal[c * 3 + 0];
        out[i * 4 + 1] = pal[c * 3 + 1];
        out[i * 4 + 2] = pal[c * 3 + 2];
        out[i * 4 + 3] = c >= 224 && c != 255 ? 255 : 0;
    }
    return out;
}

struct Capture : Renderer {
    MdlModel last;
    Picture pic;
    std::atomic<int> count{0};
    void unloadWorld() override {  }
    bool loadWorld(const BspWorld& world, const LightmapAtlas& atlas, const std::array<uint8_t, 768>& palette, std::string& err, const std::vector<std::shared_ptr<Staged>>& ready) override { return {}; }
    std::shared_ptr<Staged> stageModel(const MdlModel& model, const std::array<uint8_t, 768>& palette, const Picture* skin) override { return {}; }
    std::shared_ptr<Staged> stagePicture(const Picture& picture) override { pic = picture; return std::make_shared<Staged>(); }
    std::shared_ptr<Staged> reclaimModel(int model) override { return {}; }
    std::shared_ptr<Staged> reclaimSkin(int skin) override { return {}; }
    bool sendAhead(Staged& staged, std::string& err) override { return {}; }
    std::shared_ptr<Staged> stageTexture(const WorldTexture& texture, const std::array<uint8_t, 768>& palette) override { ++count; return {}; }
    int loadModel(const MdlModel& model, const std::array<uint8_t, 768>& palette, std::string& err, const Picture* skin, const std::shared_ptr<Staged>& ready) override { last = model; pic = skin ? *skin : Picture{}; return 0; }
    int createSkin(int model, const std::vector<uint8_t>& indices, const std::array<uint8_t, 768>& palette, std::string& err) override { return {}; }
    int createSkin(const Picture& skin, std::string& err, const std::shared_ptr<Staged>& ready) override { return {}; }
    bool updateSkin(int skin, int model, const std::vector<uint8_t>& indices, const std::array<uint8_t, 768>& palette, std::string& err) override { return {}; }
    bool updateLightmap(const LightmapAtlas& atlas, std::string& err, uint32_t first, uint32_t last) override { return {}; }
    bool renderOffscreen(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t width, uint32_t height, std::vector<uint8_t>& rgba, std::string& err, const Overlay* overlay) override { return {}; }
    void setViews(std::vector<View> others, const SplitLook& look) override {  }
    void* vkInstance() const override { return {}; }
    bool attachSurface(uint64_t surface, std::string& err) override { return {}; }
    bool present(const Camera& cam, const std::vector<DrawEntity>& entities, uint32_t width, uint32_t height, std::string& err, const Overlay* overlay) override { return {}; }
    int createOverlayTexture(const uint8_t* rgbaPremultiplied, uint32_t width, uint32_t height, std::string& err, bool tiles) override { return {}; }
    int createOverlayTexture(Staged& picture, std::string& err) override { return {}; }
    void releaseOverlayTexture(int handle) override {  }
    unsigned validationMessages() const override { return {}; }
    double gpuMicros() const override { return {}; }
    bool readsBc7() const override { return {}; }
    uint64_t videoMemory() const override { return {}; }
    void setVsync(bool on) override {  }
    void setTearFree(bool on) override {  }
    bool tearFreeAvailable() const override { return {}; }
    void setFxaa(bool on) override {  }
    void setFsr(int mode) override {  }
    std::string gpuName() const override { return {}; }
    std::vector<std::string> gpuNames() const override { return {}; }
    bool lowLatencyAvailable() const override { return {}; }
    bool dlssAvailable() const override { return {}; }
    void setLowLatency(int level) override {  }
    void inputPoint() override {  }
    void measureDelay(std::vector<float>* into) override {  }
    void setRenderScale(int percent) override {  }
    void setSmoothing(int msaa, int anisotropy, bool pixels, int skip) override {  }
    void setParticles(std::vector<DrawParticle> particles) override {  }
    void addFx(const std::vector<FxParticle>& fresh, float clock, bool clear) override {  }
    void setWide(float strength, float larger) override {  }
    void setBloom(float strength, bool keeps) override {  }
    void setLights(std::vector<DrawLight> lights) override {  }
    void setGamma(float g) override {  }
    void setFog(const Fog& f) override {  }
    void setShadows(const std::vector<std::array<float, 4>>& s, float dark) override {  }
    void setCaustics(float strength) override {  }
    void setModelShade(int mode) override {  }
    void setMapLight(float times) override {  }
    void setContrast(float c) override {  }
    void setFastSky(bool on) override {  }
    void setSkybox(const uint8_t* faces, uint32_t size) override {  }
    void setSky3d(bool on) override {  }
    void setDrawFlat(bool floors, bool walls, int floorColor, int wallColor, int mode) override {  }
    void setRefraction(int mode) override {  }
    void setWater(float alpha) override {  }
    void setOutline(float models, float world, int worldColor) override {  }
    void setMapColors(const std::array<std::array<float, 3>, 5>& colors) override {  }
    void setFastTurb(bool on) override {  }
    bool settle() override { return {}; }
};
} // namespace qw
using namespace qw;

uint64_t hashOf(const auto& v) {
    uint64_t h = 14695981039346656037ull;
    for (auto b : std::as_bytes(std::span(v))) h = (h ^ uint8_t(b)) * 1099511628211ull;
    return h;
}
void pic(const Picture& p) {
    std::cout << " pic " << p.w << ' ' << p.h << ' ' << hashOf(p.rgba);
}
void model(const MdlModel& m) {
    std::cout << " mdl " << m.flags << ' ' << m.skinWidth << ' ' << m.skinHeight << ' ' << m.vertsPerPose
              << ' ' << hashOf(m.skin) << ' ' << hashOf(m.indices) << ' ' << hashOf(m.poses)
              << ' ' << hashOf(m.frameFirstPose) << ' ' << hashOf(m.frameNumPoses);
    for (auto& s : m.moreSkins) std::cout << ' ' << hashOf(s);
    for (auto& t : m.frameTimes) if (!t.empty()) std::cout << ' ' << hashOf(t);
}
int main(int argc, char** argv) {
    if (argc != 2) return 1;
    Vfs v(argv[1], "");
    Capture r;
    Assets a(v, r);
    std::string err;
    if (!a.loadPalette(err)) return 2;
    a.patient_ = true;
    a.art.world = a.art.items = a.art.weapons = 1;
    a.art.skins["rl"] = "gold";
    for (auto list : {findSkins(v), Assets::ownBodies(v)})
        for (auto& s : list) std::cout << s.weapon << ' ' << s.id << ' ' << s.name << ' ' << s.author << ' ' << s.frags << '\n';
    for (bool glow : {true, false}) {
        a.art.lumas = glow;
        for (std::string key : {"progs/v_rock2.mdl", "progs/armor.mdl", "progs/armor.mdl|1", "progs/armor.mdl|3",
                                "progs/armor.mdl|4", "progs/armor.mdl|5", "progs/armor.mdl|6", "progs/backpack.mdl",
                                "progs/eyes.mdl", "progs/bad.mdl", "maps/b_new.bsp", kOwnBolt}) {
            auto l = a.readModel(key);
            std::cout << key;
            if (l.mdl) model(*l.mdl);
            for (auto& p : l.skins) pic(p.value_or(Picture{}));
            std::cout << '\n';
        }
    }
    a.art.lumas = true;
    auto md = a.readModel("progs/player.mdl").mdl;
    if (!md) return 3;
    std::cout << "pcx " << hashOf(a.dressed(*md, "shirt")) << '\n';
    a.art.body = "nova";
    auto body = a.readArt("progs/player.mdl");
    if (!body.mdl || body.skins.size() != 3 || !body.skins[0]) return 4;
    a.body_.base = body.skins[0];
    a.body_.shirt = body.skins[1];
    a.body_.pants = body.skins[2];
    int colors = (8 << 8) | 31;
    std::cout << "body";
    model(*body.mdl);
    pic(dressBody(*a.body_.base, a.body_.shirt, a.body_.pants, colors, a.palette_));
    for (auto s : {"flat", "red", "shirt"}) pic(a.skinPicture(s, true).value_or(Picture{}));
    std::cout << '\n';
    for (int mode = 0; mode <= 4; ++mode) {
        SceneEntity e;
        e.colors = colors; e.skin = "shirt"; e.tint = 0x40c0ff; e.tintMode = mode;
        a.tintedSkin(e, *md, false);
        std::cout << "tint " << mode;
        pic(r.pic);
        std::cout << '\n';
    }
    a.simpleItems = 12;
    for (int i = 0; i < 4; ++i) {
        a.simpleOurs = i;
        auto s = a.simple("maps/b_box.bsp", 0);
        if (s.first < 0) return 5;
        std::cout << "simple " << hashOf(s.second);
        model(r.last); pic(r.pic);
        std::cout << '\n';
    }
    auto box = a.crate("maps/b_box.bsp");
    std::cout << "box " << hashOf(box.box);
    model(r.last);
    std::cout << '\n';
    auto file = v.read("skins/red.tga"), luma = v.read("skins/red_luma.tga");
    if (!file || !luma) return 6;
    TextureCache::Source source{std::make_shared<const std::vector<uint8_t>>(*file), std::make_shared<const std::vector<uint8_t>>(*luma), 8192};
    auto picture = openPicture(*file, &*luma, 8192);
    if (!picture) return 7;
    std::cout << "bc7 " << TextureCache::keyOf(source) << ' ' << hashOf(packBc7(*picture)) << '\n';
    for (int look : {0, 1, 2, 6}) {
        r.count = 0;
        a.art.world = look;
        a.art.colorLight = look != 0;
        if (look == 2) a.art.texturePack = "textures/packs/all/test";
        else a.art.texturePack.clear();
        auto p = a.prepare("maps/test.bsp", {"maps/b_box.bsp", "maps/b_box.bsp", "maps/b_new.bsp"});
        if (!p.world || !p.err.empty()) return 8;
        std::cout << "map " << r.count << ' ' << p.itemBrushes.size() << ' ' << p.atlas.size << ' ' << p.atlas.channels
                  << ' ' << hashOf(p.atlas.pixels) << ' ' << hashOf(p.atlas.facePos) << ' ' << hashOf(p.sky)
                  << ' ' << p.lamps.size() << ' ' << p.world->creases.size();
        for (auto& f : p.world->faces) std::cout << ' ' << f.wet;
        for (auto& t : p.world->textures) pic(t.picture);
        std::cout << '\n';
    }
}

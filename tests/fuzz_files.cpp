// The readers of files that come from others (maps a server sends, models, skins, sounds, demos, configs): damaged ones
// must be refused, never crash. The first byte of the input picks the reader, the rest is the file.
// With clang this is a libFuzzer target. Built with FUZZ_MAIN (any compiler) it damages real files by itself:
//   fuzz-files SECONDS SEED FILE...
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <exception>
#include <filesystem>
#include <fstream>
#include <iterator>
#include <random>
#include <string>
#include <vector>

#include "client/cfgimport.h"
#include "client/minimap.h"
#include "client/settings.h"
#include "client/sound.h"
#include "client/teamplay.h"
#include "demo/player.h"
#include "fs/vfs.h"
#include "net/qtv.h"
#include "world/bsp.h"
#include "world/lightmap.h"
#include "world/mdl.h"
#include "world/pmove.h"

namespace {
const char* const kKinds[] = {".bsp", ".mdl", ".spr", ".md3", ".pcx", ".wav", ".loc", ".cfg", ".gz", ".mvd", ".qwd", ".mvdz"};

void useMap(const std::vector<uint8_t>& f) {
    const bool valid = qw::validBsp(f);
    (void)qw::mapChecksums(f);
    if (const auto c = qw::Collision::load(f)) {
        const float a[3] = {0, 0, 24}, b[3] = {900, -700, -300};
        for (size_t m = 0; m < std::min<size_t>(c->models(), 8); m++) (void)c->trace({{static_cast<int>(m), {0, 0, 0}}}, a, b);
        (void)c->traceLine({{0, {0, 0, 0}}}, a, b);
        (void)c->pointContents(a);
    }
    if (!valid) return;
    auto w = qw::loadBspWorld(f);
    if (!w) return;
    static const std::vector<uint8_t> palette(768, 128);
    (void)qw::lamps(*w, palette.data());
    (void)qw::skyTriangles(*w);
    (void)qw::textureAnims(w->textures);
    if (w->indices.size() < 60000) (void)qw::drawMiniMap(qw::miniMapShape(*w), qw::miniMapView(qw::miniMapShape(*w), true), 32);
    std::array<float, 64> one;
    one.fill(1);
    const auto atlas = qw::buildLightmapAtlas(*w, one);
    if (!atlas.size) return;
    const float p[3] = {0, 0, 24};
    (void)qw::FloorLight(*w).at(atlas, p);
}

void useModel(std::optional<qw::MdlModel> m) {
    if (!m) return;
    (void)qw::mdlPose(*m, 3, 1.5);
    auto bare = *m;
    qw::dropFullbright(bare);
    qw::weld(*m);
}

void useDemo(const std::vector<uint8_t>& f, const char* ext) {
    static const std::string base = (std::filesystem::temp_directory_path() / ("qwnext-fuzz-" + std::to_string(std::random_device{}()))).string();
    const std::string path = base + ext;
    { std::ofstream(path, std::ios::binary).write(reinterpret_cast<const char*>(f.data()), static_cast<std::streamsize>(f.size())); }
    {
        qw::DemoPlayer d(path);
        (void)d.length();
        for (int i = 0; i < 40 && d.ok() && !d.finished(); i++) d.advance(i < 20 ? 0.1 : 5);
    }
    std::error_code ec;
    std::filesystem::remove(path, ec);
    if (ext[1] != 'm') return;
    (void)qw::QtvAnswer::read(f);
    qw::DemoPlayer live(std::make_unique<qw::QtvStream>(f), 1);  // the same bytes as a QTV would send them
    for (int i = 0; i < 40 && !live.finished(); i++) live.advance(i < 20 ? 0.1 : 5);
}
}  // namespace

extern "C" int LLVMFuzzerTestOneInput(const uint8_t* data, size_t size) {
    if (!size) return 0;
    const std::vector<uint8_t> f(data + 1, data + size);
    const std::string text(f.begin(), f.end());
    try {
        switch (data[0] % std::size(kKinds)) {
            case 0: useMap(f); break;
            case 1: useModel(qw::loadMdl(f)); break;
            case 2: if (auto s = qw::loadSprFrames(f)) for (auto& m : *s) useModel(std::move(m)); break;
            case 3: { std::string skin; useModel(qw::loadMd3(f, skin)); break; }
            case 4: (void)qw::loadPcxSkin(f, 296, 194); break;
            case 5: (void)qw::loadWav(f); break;
            case 6: (void)qw::readLocs(text); break;
            case 7: (void)qw::Settings::parse(text).serialize(); (void)qw::importEzCfg(text); break;
            case 8: (void)qw::gunzip(f); break;
            case 9: useDemo(f, ".mvd"); break;
            case 10: useDemo(f, ".qwd"); break;
            case 11: useDemo(f, ".mvdz"); break;
        }
    } catch (const std::exception&) {
        // Refusing is the expected outcome; crashes are the bugs.
    }
    return 0;
}

#ifdef FUZZ_MAIN
int main(int argc, char** argv) {
    if (argc < 4) return std::fprintf(stderr, "usage: fuzz-files SECONDS SEED FILE...\n"), 2;
    const auto until = std::chrono::steady_clock::now() + std::chrono::seconds(std::atoi(argv[1]));
    std::mt19937 rng(static_cast<unsigned>(std::atoi(argv[2])));
    const auto pick = [&](size_t n) { return n ? static_cast<size_t>(rng()) % n : 0; };
    std::vector<std::vector<uint8_t>> seeds;
    for (int i = 3; i < argc; i++) {
        const std::filesystem::path p = argv[i];
        for (size_t k = 0; k < std::size(kKinds); k++)
            if (p.extension() == kKinds[k]) {
                std::ifstream in(p, std::ios::binary);
                std::vector<uint8_t> s{static_cast<uint8_t>(k)};
                s.insert(s.end(), std::istreambuf_iterator<char>(in), {});
                if (s.size() > (3u << 20)) s.resize(3u << 20);
                LLVMFuzzerTestOneInput(s.data(), s.size());  // whole, it must work too
                seeds.push_back(std::move(s));
            }
    }
    static constexpr uint32_t kOdd[] = {0, 1, 0xffffffff, 0x7fffffff, 0x80000000, 0xffff, 0x8000, 0x10000, 0x40000000, 0x7fc00000, 0x7f800000, 0xfffffffe};
    size_t runs = 0;
    const std::string keep = std::string("fuzz-crash-") + argv[2] + ".bin";  // what was being read when it stopped
    while (!seeds.empty() && std::chrono::steady_clock::now() < until) {
        std::vector<uint8_t> f = seeds[pick(seeds.size())];
        for (size_t n = 1 + pick(6); n--;) {
            if (f.size() < 8) break;
            const size_t head = std::min<size_t>(f.size() - 5, 256), at = 1 + (pick(2) ? pick(head) : pick(f.size() - 5));
            switch (pick(5)) {
                case 0: f[at] = static_cast<uint8_t>(rng()); break;
                case 1: { const uint32_t v = kOdd[pick(std::size(kOdd))]; std::memcpy(&f[1 + (at - 1) / 4 * 4], &v, 4); break; }
                case 2: { uint32_t v; std::memcpy(&v, &f[at], 4); v += static_cast<uint32_t>(pick(65)) - 32; std::memcpy(&f[at], &v, 4); break; }
                case 3: f.resize(std::max<size_t>(8, pick(4) ? f.size() - pick(std::min<size_t>(f.size(), 512)) : pick(f.size()))); break;
                case 4: { const size_t from = 1 + pick(f.size() - 1), len = std::min({pick(64) + 1, f.size() - from, f.size() - at}); std::memmove(&f[at], &f[from], len); break; }
            }
        }
        std::ofstream(keep, std::ios::binary).write(reinterpret_cast<const char*>(f.data()), static_cast<std::streamsize>(f.size()));
        const auto t0 = std::chrono::steady_clock::now();
        LLVMFuzzerTestOneInput(f.data(), f.size());
        const double took = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
        if (took > 8) return std::printf("slow: %.1f s for kind %s, kept in %s\n", took, kKinds[f[0]], keep.c_str()), 1;
        runs++;
    }
    std::error_code ec;
    std::filesystem::remove(keep, ec);
    std::printf("fuzz-files: %zu damaged files from %zu seeds, no crash\n", runs, seeds.size());
    return seeds.empty() ? 1 : 0;
}
#endif

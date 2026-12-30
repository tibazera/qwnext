// Synthetic asset corpus runner against the real C++ qwcore fs/world parsers.
// Outputs deterministic TSV lines for differential comparison with Rust (`examples/assets.rs`).
#include <cstdint>
#include <cstring>
#include <iomanip>
#include <iostream>
#include <string>
#include <vector>

#include "fs/vfs.h"
#include "world/bsp.h"
#include "world/lightmap.h"
#include "world/mdl.h"

namespace {

void pushU32(std::vector<uint8_t>& b, uint32_t v) {
    for (int i = 0; i < 4; ++i) b.push_back(static_cast<uint8_t>((v >> (i * 8)) & 0xff));
}
void pushI32(std::vector<uint8_t>& b, int32_t v) { pushU32(b, static_cast<uint32_t>(v)); }
void pushF32(std::vector<uint8_t>& b, float v) {
    uint32_t bits = 0;
    std::memcpy(&bits, &v, 4);
    pushU32(b, bits);
}
void setLump(std::vector<uint8_t>& b, int idx, uint32_t ofs, uint32_t len) {
    for (int i = 0; i < 4; ++i) {
        b[4 + idx * 8 + i] = static_cast<uint8_t>((ofs >> (i * 8)) & 0xff);
        b[8 + idx * 8 + i] = static_cast<uint8_t>((len >> (i * 8)) & 0xff);
    }
}

std::vector<uint8_t> makeBsp2() {
    std::vector<uint8_t> b(4 + 15 * 8, 0);
    std::memcpy(b.data(), "BSP2", 4);
    const char ents[] = "{\n\"classname\" \"worldspawn\"\n\"sky\" \"test_sky\"\n}\n";
    uint32_t eOfs = static_cast<uint32_t>(b.size());
    b.insert(b.end(), ents, ents + sizeof(ents));
    setLump(b, 0, eOfs, static_cast<uint32_t>(sizeof(ents)));

    uint32_t tOfs = static_cast<uint32_t>(b.size());
    pushI32(b, 1);
    pushI32(b, 8);
    std::vector<uint8_t> mt(40, 0);
    std::memcpy(mt.data(), "wall", 4);
    mt[16] = 64;
    mt[20] = 64;
    b.insert(b.end(), mt.begin(), mt.end());
    setLump(b, 2, tOfs, static_cast<uint32_t>(b.size()) - tOfs);

    uint32_t vOfs = static_cast<uint32_t>(b.size());
    const float pts[4][3] = {{0, 0, 0}, {16, 0, 0}, {16, 16, 0}, {0, 16, 0}};
    for (auto& p : pts) for (float c : p) pushF32(b, c);
    setLump(b, 3, vOfs, 48);

    uint32_t edOfs = static_cast<uint32_t>(b.size());
    const uint32_t eds[4][2] = {{0, 1}, {1, 2}, {2, 3}, {3, 0}};
    for (auto& e : eds) { pushU32(b, e[0]); pushU32(b, e[1]); }
    setLump(b, 12, edOfs, 32);

    uint32_t seOfs = static_cast<uint32_t>(b.size());
    for (int32_t i = 0; i < 4; ++i) pushI32(b, i);
    setLump(b, 13, seOfs, 16);

    uint32_t tiOfs = static_cast<uint32_t>(b.size());
    std::vector<uint8_t> ti(40, 0);
    float one = 1.0f;
    std::memcpy(ti.data() + 0, &one, 4);
    std::memcpy(ti.data() + 20, &one, 4);
    b.insert(b.end(), ti.begin(), ti.end());
    setLump(b, 6, tiOfs, 40);

    uint32_t lOfs = static_cast<uint32_t>(b.size());
    b.insert(b.end(), {64, 128, 192, 255});
    setLump(b, 8, lOfs, 4);

    uint32_t fOfs = static_cast<uint32_t>(b.size());
    std::vector<uint8_t> f(28, 0);
    int32_t nEdges = 4;
    std::memcpy(f.data() + 12, &nEdges, 4);
    f[20] = 0; f[21] = 255; f[22] = 255; f[23] = 255;
    b.insert(b.end(), f.begin(), f.end());
    setLump(b, 7, fOfs, 28);

    uint32_t mOfs = static_cast<uint32_t>(b.size());
    std::vector<uint8_t> m(64, 0);
    int32_t nf = 1;
    std::memcpy(m.data() + 60, &nf, 4);
    b.insert(b.end(), m.begin(), m.end());
    setLump(b, 14, mOfs, 64);
    return b;
}

std::vector<uint8_t> makeMdl() {
    std::vector<uint8_t> b;
    b.insert(b.end(), {'I', 'D', 'P', 'O'});
    pushI32(b, 6);
    for (float v : {1.0f, 1.0f, 1.0f, 0.0f, 0.0f, 0.0f}) pushF32(b, v);
    b.insert(b.end(), 16, 0);
    for (int32_t v : {1, 4, 4, 3, 1, 1, 0, 8, 0}) pushI32(b, v);
    pushI32(b, 0);
    b.insert(b.end(), 16, 12);
    for (auto st : {std::array<int32_t, 3>{0, 0, 0}, {1, 1, 0}, {0, 0, 2}})
        for (int32_t v : st) pushI32(b, v);
    for (int32_t v : {0, 0, 1, 2}) pushI32(b, v);
    pushI32(b, 0);
    b.insert(b.end(), 24, 0);
    b.insert(b.end(), {0, 0, 0, 0, 10, 0, 0, 0, 0, 10, 0, 0});
    return b;
}

}  // namespace

int main() {
    const char* paths[] = {
        "maps/dm6.bsp", "id1/pak0.pak", "", "/etc/passwd", "a\\b",
        "C:/maps/dm6.bsp", "../dm6.bsp", "maps/../dm6.bsp", "./dm6.bsp", "maps//dm6.bsp",
    };
    for (const char* p : paths)
        std::cout << "safe_path\t" << (std::strlen(p) ? p : "-") << "\t" << (qw::safeRelativePath(p) ? 1 : 0) << "\n";

    auto bsp = makeBsp2();
    std::cout << "valid_bsp\tbsp2\t" << (qw::validBsp(bsp) ? 1 : 0) << "\n";
    auto cs = qw::mapChecksums(bsp);
    std::cout << "map_checksums\tbsp2\t" << (cs ? cs->checksum : 0) << "\t" << (cs ? cs->checksum2 : 0) << "\n";
    std::cout << "client_checksum\tdm6_gpl\t" << qw::clientMapChecksum("maps/dm6.bsp", 0x200c8b5d) << "\n";
    std::cout << "client_checksum\tdm3_custom\t" << qw::clientMapChecksum("maps/dm3.bsp", 42) << "\n";

    auto w = qw::loadBspWorld(bsp);
    std::cout << "bsp_load\tbsp2\t" << (w ? 1 : 0) << "\t" << (w ? w->models.size() : 0) << "\t"
              << (w ? w->faces.size() : 0) << "\t" << (w ? w->vertices.size() : 0) << "\t"
              << (w ? w->indices.size() : 0) << "\t" << (w ? w->sky : "-") << "\n";
    if (w) {
        std::array<float, 64> scales{};
        scales.fill(1.0f);
        auto atlas = qw::buildLightmapAtlas(*w, scales);
        std::cout << "lightmap\tbsp2\t" << atlas.size << "\t" << atlas.channels << "\t"
                  << int(atlas.pixels[0]) << "\t" << int(atlas.pixels[1]) << "\n";
    }

    std::vector<uint8_t> bsp30(4 + 15 * 8 + 64, 0);
    bsp30[0] = 30;
    std::cout << "bsp_load\tbsp30\t" << (qw::loadBspWorld(bsp30) ? 1 : 0) << "\n";

    auto mdl = qw::loadMdl(makeMdl());
    std::cout << "mdl_load\tbasic\t" << (mdl ? 1 : 0) << "\t" << (mdl ? mdl->flags : 0) << "\t"
              << (mdl ? mdl->vertsPerPose : 0) << "\t" << (mdl ? mdl->poses.size() : 0) << "\n";
    if (mdl) {
        std::cout << "mdl_st1\tbasic\t" << std::fixed << std::setprecision(2) << mdl->poses[1].st[0] << "\t" << mdl->poses[1].st[1] << "\n";
    }

    std::vector<uint8_t> spr;
    spr.insert(spr.end(), {'I', 'D', 'S', 'P'});
    pushI32(spr, 1);
    spr.insert(spr.end(), 16, 0);
    pushI32(spr, 1);
    spr.insert(spr.end(), 8, 0);
    for (int32_t v : {0, -1, 1, 2, 2}) pushI32(spr, v);
    spr.insert(spr.end(), {1, 2, 3, 255});
    auto sp = qw::loadSprFrames(spr);
    std::cout << "spr_load\tbasic\t" << (sp ? sp->size() : 0) << "\t" << (sp ? (*sp)[0].flags : 0) << "\n";

    std::vector<uint8_t> pcx(128, 0);
    pcx[0] = 0x0a; pcx[2] = 1; pcx[3] = 8; pcx[65] = 1;
    pcx[8] = 1; pcx[10] = 0; pcx[66] = 4;
    pcx.insert(pcx.end(), {0xc4, 9});
    auto skin = qw::loadPcxSkin(pcx, 3, 2);
    std::cout << "pcx_load\tstride\t" << (skin ? 1 : 0);
    if (skin) for (uint8_t c : *skin) std::cout << "\t" << int(c);
    std::cout << "\n";

    std::cout << "lightstyle\tm\t" << std::fixed << std::setprecision(4) << qw::lightstyleScale("m", 0.0) << "\n";
    std::cout << "lightstyle\ta\t" << std::fixed << std::setprecision(4) << qw::lightstyleScale("a", 0.0) << "\n";
    std::cout << "lightstyle\tam\t" << std::fixed << std::setprecision(4) << qw::lightstyleScale("am", 0.1) << "\n";
    return 0;
}

#include "ui/font.h"

#include <ft2build.h>
#include FT_FREETYPE_H

#include <algorithm>
#include <cstdio>

namespace qw {

std::vector<uint8_t> latin1(const std::string& s) {
    std::vector<uint8_t> out;
    for (size_t i = 0; i < s.size();) {
        uint8_t c = static_cast<uint8_t>(s[i]);
        if (c < 0x80) { out.push_back(c); i++; continue; }
        if ((c & 0xE0) == 0xC0 && i + 1 < s.size() && (static_cast<uint8_t>(s[i + 1]) & 0xC0) == 0x80) {
            unsigned cp = ((c & 0x1Fu) << 6) | (static_cast<uint8_t>(s[i + 1]) & 0x3Fu);
            out.push_back(cp >= 0x80 && cp <= 0xFF ? static_cast<uint8_t>(cp) : '?');
            i += 2;
            continue;
        }
        out.push_back('?');  // longer sequence or stray byte: skip its continuation bytes
        i++;
        while (i < s.size() && (static_cast<uint8_t>(s[i]) & 0xC0) == 0x80) i++;
    }
    return out;
}

Picture platePicture(const std::string& font, const std::string& words, uint32_t w, uint32_t h) {
    Picture out;
    FT_Library lib = nullptr;
    FT_Face face = nullptr;
    if (w < 32 || h < 32 || FT_Init_FreeType(&lib)) return out;
    const std::vector<uint8_t> text = latin1(words);
    if (!FT_New_Face(lib, font.c_str(), 0, &face)) {
        const int edge = std::max(2, static_cast<int>(h) / 22), gap = static_cast<int>(h) / 12;
        const auto wide = [&](uint32_t size) {
            FT_Set_Pixel_Sizes(face, 0, size);
            long sum = 0;
            for (const uint8_t c : text) if (!FT_Load_Char(face, c, FT_LOAD_DEFAULT)) sum += face->glyph->advance.x >> 6;
            return sum;
        };
        uint32_t size = h * 3 / 4;
        if (const long room = static_cast<long>(w) - 4 * (edge + gap), now = wide(size); now > room && now > 0) size = std::max<uint32_t>(8, static_cast<uint32_t>(size * room / now));
        long pen = (static_cast<long>(w) - wide(size)) / 2;
        long top = 0;  // of a capital: what is centred
        if (!FT_Load_Char(face, 'H', FT_LOAD_DEFAULT)) top = face->glyph->metrics.height >> 6;
        const long base = (static_cast<long>(h) + top) / 2;
        out.w = w, out.h = h;
        out.rgba.resize(size_t{w} * h * 4);
        for (uint32_t y = 0; y < h; y++)
            for (uint32_t x = 0; x < w; x++) {
                const int in = static_cast<int>(std::min({x, y, w - 1 - x, h - 1 - y}));
                const bool brass = in < edge || (in >= edge + gap / 2 && in < edge + gap / 2 + std::max(1, edge / 3));
                const uint8_t* c = brass ? reinterpret_cast<const uint8_t*>("\xc8\x96\x50") : reinterpret_cast<const uint8_t*>("\x1a\x18\x1d");
                uint8_t* p = &out.rgba[(size_t{y} * w + x) * 4];
                p[0] = c[0], p[1] = c[1], p[2] = c[2], p[3] = 255;
            }
        for (const uint8_t c : text) {
            if (FT_Load_Char(face, c, FT_LOAD_RENDER | FT_LOAD_NO_BITMAP)) continue;
            const FT_GlyphSlot s = face->glyph;
            for (long y = 0; y < static_cast<long>(s->bitmap.rows); y++)
                for (long x = 0; x < static_cast<long>(s->bitmap.width); x++) {
                    const long px = pen + s->bitmap_left + x, py = base - s->bitmap_top + y;
                    if (px < 0 || py < 0 || px >= static_cast<long>(w) || py >= static_cast<long>(h)) continue;
                    const int a = s->bitmap.buffer[y * s->bitmap.pitch + x];
                    uint8_t* p = &out.rgba[(static_cast<size_t>(py) * w + static_cast<size_t>(px)) * 4];
                    const int ink[3] = {255, 226, 170};
                    for (int k = 0; k < 3; k++) p[k] = static_cast<uint8_t>((p[k] * (255 - a) + ink[k] * a) / 255);
                }
            pen += s->advance.x >> 6;
        }
        FT_Done_Face(face);
    }
    FT_Done_FreeType(lib);
    return out;
}

std::string uiFontPath() {  // the font we ship (ui/fonts, DejaVu license), else the system one
    for (const char* p : {"ui/fonts/DejaVuSans.ttf", "../ui/fonts/DejaVuSans.ttf"})
        if (FILE* f = std::fopen(p, "rb")) { std::fclose(f); return p; }
    return defaultFontPath();
}

std::string defaultFontPath() {
    const char* candidates[] = {"/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/TTF/DejaVuSans.ttf",
                                "/usr/share/fonts/dejavu/DejaVuSans.ttf", "C:/Windows/Fonts/segoeui.ttf", "C:/Windows/Fonts/arial.ttf"};
    for (const char* p : candidates)
        if (FILE* f = std::fopen(p, "rb")) { std::fclose(f); return p; }
    return {};
}

Font::Font(Renderer& r, const std::string& path, int pixelSize) : r_(r), glyphs_(256) {
    FT_Library lib = nullptr;
    FT_Face face = nullptr;
    if (FT_Init_FreeType(&lib)) { error_ = "FreeType init failed"; return; }
    if (FT_New_Face(lib, path.c_str(), 0, &face) || FT_Set_Pixel_Sizes(face, 0, static_cast<FT_UInt>(pixelSize))) {
        error_ = "cannot load font " + path;
        if (face) FT_Done_Face(face);
        FT_Done_FreeType(lib);
        return;
    }
    ascent_ = static_cast<int>(face->size->metrics.ascender >> 6);
    lineHeight_ = static_cast<int>(face->size->metrics.height >> 6);
    // Shelf-pack glyphs 32..255 into a fixed-width atlas with a 1-pixel gap.
    const int atlasW = 512;
    std::vector<uint8_t> alpha;
    int x = 1, y = 1, shelf = 0, atlasH = 0;
    struct Placed { int x, y; };
    std::vector<Placed> at(256, {0, 0});
    std::vector<std::vector<uint8_t>> bitmaps(256);
    for (int c = 32; c < 256; c++) {
        if (c >= 127 && c < 160) continue;  // control range of Latin-1
        if (FT_Load_Char(face, static_cast<FT_ULong>(c), FT_LOAD_RENDER | FT_LOAD_NO_BITMAP)) continue;
        FT_GlyphSlot g = face->glyph;
        if (g->bitmap.width && g->bitmap.rows && g->bitmap.pixel_mode != FT_PIXEL_MODE_GRAY) continue;
        Glyph& gl = glyphs_[c];
        gl.w = static_cast<int>(g->bitmap.width);
        gl.h = static_cast<int>(g->bitmap.rows);
        gl.left = g->bitmap_left;
        gl.top = g->bitmap_top;
        gl.advance = static_cast<float>(g->advance.x) / 64.0f;
        if (gl.w > atlasW - 2) gl.w = atlasW - 2;
        if (x + gl.w + 1 > atlasW) { x = 1; y += shelf + 1; shelf = 0; }
        at[c] = {x, y};
        bitmaps[c].resize(static_cast<size_t>(gl.w) * gl.h);
        for (int row = 0; row < gl.h; row++)
            std::copy_n(g->bitmap.buffer + row * g->bitmap.pitch, gl.w, bitmaps[c].begin() + static_cast<long>(row) * gl.w);
        x += gl.w + 1;
        shelf = std::max(shelf, gl.h);
        atlasH = y + shelf + 1;
    }
    FT_Done_Face(face);
    FT_Done_FreeType(lib);
    if (!atlasH) { error_ = "font has no renderable Latin-1 glyphs: " + path; return; }
    // Atlas: white premultiplied by coverage. Pixel (0,0) stays transparent.
    std::vector<uint8_t> rgba(static_cast<size_t>(atlasW) * atlasH * 4, 0);
    for (int c = 32; c < 256; c++) {
        Glyph& gl = glyphs_[c];
        for (int row = 0; row < gl.h; row++)
            for (int col = 0; col < gl.w; col++) {
                uint8_t a = bitmaps[c][static_cast<size_t>(row) * gl.w + col];
                uint8_t* p = &rgba[(static_cast<size_t>(at[c].y + row) * atlasW + at[c].x + col) * 4];
                p[0] = p[1] = p[2] = p[3] = a;
            }
        gl.u0 = static_cast<float>(at[c].x) / atlasW;
        gl.v0 = static_cast<float>(at[c].y) / atlasH;
        gl.u1 = static_cast<float>(at[c].x + gl.w) / atlasW;
        gl.v1 = static_cast<float>(at[c].y + gl.h) / atlasH;
    }
    texture_ = r_.createOverlayTexture(rgba.data(), atlasW, static_cast<uint32_t>(atlasH), error_);
}

Font::~Font() {
    if (texture_ >= 0) r_.releaseOverlayTexture(texture_);
}

float Font::width(const std::string& utf8) const {
    float w = 0;
    for (uint8_t c : latin1(utf8)) w += glyphs_[glyphs_[c].advance > 0 ? c : '?'].advance;
    return w;
}

void Font::draw(Overlay& o, float x, float y, const std::string& utf8, const uint8_t rgba[4]) const {
    if (texture_ < 0) return;
    const uint32_t first = static_cast<uint32_t>(o.indices.size());
    float pen = x;
    const float base = y + ascent_;
    for (uint8_t c : latin1(utf8)) {
        const Glyph& g = glyphs_[glyphs_[c].advance > 0 ? c : '?'];
        if (g.w && g.h) {
            const float x0 = pen + g.left, y0 = base - g.top, x1 = x0 + g.w, y1 = y0 + g.h;
            const uint32_t v = static_cast<uint32_t>(o.vertices.size());
            o.vertices.push_back({{x0, y0}, {rgba[0], rgba[1], rgba[2], rgba[3]}, {g.u0, g.v0}});
            o.vertices.push_back({{x1, y0}, {rgba[0], rgba[1], rgba[2], rgba[3]}, {g.u1, g.v0}});
            o.vertices.push_back({{x1, y1}, {rgba[0], rgba[1], rgba[2], rgba[3]}, {g.u1, g.v1}});
            o.vertices.push_back({{x0, y1}, {rgba[0], rgba[1], rgba[2], rgba[3]}, {g.u0, g.v1}});
            for (uint32_t i : {0u, 1u, 2u, 0u, 2u, 3u}) o.indices.push_back(v + i);
        }
        pen += g.advance;
    }
    const uint32_t count = static_cast<uint32_t>(o.indices.size()) - first;
    if (!count) return;
    if (!o.draws.empty() && o.draws.back().texture == texture_ && !o.draws.back().scissor &&
        o.draws.back().firstIndex + o.draws.back().indexCount == first)
        o.draws.back().indexCount += count;  // merge with the previous text run
    else
        o.draws.push_back({first, count, texture_});
}

}  // namespace qw

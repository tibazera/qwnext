#include "ui/charset.h"

#include <RmlUi/Core.h>
#include <RmlUi/Core/CallbackTexture.h>
#include <RmlUi/Core/MeshUtilities.h>
#include <RmlUi/Core/RenderManager.h>
#include <RmlUi/Core/StringUtilities.h>

#include <cmath>
#include <map>

#include "FontEngineInterfaceDefault.h"  // from RmlUi's own sources

namespace qw {

unsigned char charsetGlyph(char32_t c) {
    static const char kLatin[] =  // U+00C0 to U+00FF
        "AAAAAAACEEEEIIIIDNOOOOOxOUUUUYPsaaaaaaaceeeeiiiidnooooo/ouuuuypy";
    if (c >= 32 && c < 127) return static_cast<unsigned char>(c);
    if (c >= 0xE000 && c <= 0xE0FF) return static_cast<unsigned char>(c);  // qwGlyphs
    if (c >= 0xC0 && c <= 0xFF) return static_cast<unsigned char>(kLatin[c - 0xC0]);
    if (c == 0xA0) return ' ';
    if (c == 0xB7 || c == 0x2022) return 5;  // Quake's own dot
    if (c == 0x2013 || c == 0x2014 || c == 0x2212) return '-';
    if (c == 0xD7) return 'x';
    return '?';
}

Picture charsetAt(const Picture& p, int cell) {
    const uint32_t n = static_cast<uint32_t>(cell) * 16;
    Picture out{n, n, std::vector<uint8_t>(size_t{n} * n * 4)};
    for (uint32_t y = 0; y < n; y++)
        for (uint32_t x = 0; x < n; x++) {
            const uint32_t x0 = x * p.w / n, x1 = std::max(x0 + 1, (x + 1) * p.w / n), y0 = y * p.h / n, y1 = std::max(y0 + 1, (y + 1) * p.h / n);
            uint32_t sum[4] = {};
            for (uint32_t v = y0; v < y1; v++)
                for (uint32_t u = x0; u < x1; u++) {
                    const uint8_t* t = &p.rgba[(size_t{v} * p.w + u) * 4];
                    for (int k = 0; k < 3; k++) sum[k] += t[k] * t[3] / 255u;
                    sum[3] += t[3];
                }
            for (int k = 0; k < 4; k++) out.rgba[(size_t{y} * n + x) * 4 + k] = static_cast<uint8_t>(sum[k] / ((x1 - x0) * (y1 - y0)));
        }
    return out;
}

struct CharsetFont::Engine final : Rml::FontEngineInterfaceDefault {
    struct Face {
        Rml::FontMetrics metrics{};
        int cell = 0;
        Picture picture;  // at this size
        Rml::CallbackTexture texture;
    };
    // By family and size; a handle is the address of one.
    // ponytail: faces of a charset no longer in use stay until the end, some 300 KB for each one looked at.
    std::map<std::pair<std::string, int>, Face> faces;
    Picture picture, menu;
    std::string family;
    int sets = 0;

    Face* mine(Rml::FontFaceHandle h) {
        for (auto& [key, f] : faces)
            if (reinterpret_cast<Rml::FontFaceHandle>(&f) == h) return &f;
        return nullptr;
    }
    void Shutdown() override {
        faces.clear();
        FontEngineInterfaceDefault::Shutdown();
    }
    Rml::FontFaceHandle GetFontFaceHandle(const Rml::String& name, Rml::Style::FontStyle style, Rml::Style::FontWeight weight, int size) override {
        if (name == "quake" && !menu.w) return FontEngineInterfaceDefault::GetFontFaceHandle("saira condensed", style, weight, size);  // not there yet
        const bool ofMenu = name == "quake" && menu.w;  // the letters of the Classic menu, whatever the game uses
        const bool larger = !family.empty() && name.rfind(family + "x", 0) == 0;  // charset5x130: as large as at 100, and 1.3 times that
        if (!ofMenu && ((name != family && !larger) || family.empty())) return FontEngineInterfaceDefault::GetFontFaceHandle(name, style, weight, size);
        auto [it, fresh] = faces.try_emplace({name, size});
        if (fresh) {  // square glyphs, a little smaller than the size asked for: at full size a line would be twice as long
            Face& f = it->second;
            const Picture& from = ofMenu ? menu : picture;
            const float by = larger ? std::max(std::strtof(name.c_str() + family.size() + 1, nullptr), 10.0f) / 100 : 1;
            f.cell = std::max(8, static_cast<int>(std::lround(static_cast<float>(size) / by * 0.8f)));
            if (const int own = static_cast<int>(from.w / 16); f.cell > own) f.cell = std::max(1, static_cast<int>(std::lround(static_cast<float>(f.cell) / own))) * own;  // whole pixels
            if (larger) f.cell = std::max(6, static_cast<int>(std::lround(static_cast<float>(f.cell) * by)));
            const int own = static_cast<int>(from.w / 16);
            f.picture = f.cell > own && own && f.cell % own ? charsetAt(charsetAt(from, own * (f.cell / own + 1) * 3), f.cell) : charsetAt(from, f.cell);  // made larger first, so that all the strokes come out alike
            f.metrics.size = size;
            f.metrics.ascent = f.cell * 0.875f;  // letters stand on the seventh of eight rows
            f.metrics.descent = f.cell * 0.125f;
            f.metrics.line_spacing = std::ceil(f.cell * 1.2f);
            f.metrics.x_height = f.cell * 0.6f;
            f.metrics.underline_position = 1;
            f.metrics.underline_thickness = 1;
        }
        return reinterpret_cast<Rml::FontFaceHandle>(&it->second);
    }
    Rml::FontEffectsHandle PrepareFontEffects(Rml::FontFaceHandle h, const Rml::FontEffectList& fx) override {
        return mine(h) ? 0 : FontEngineInterfaceDefault::PrepareFontEffects(h, fx);  // charsets bring their own outline
    }
    const Rml::FontMetrics& GetFontMetrics(Rml::FontFaceHandle h) override {
        const Face* f = mine(h);
        return f ? f->metrics : FontEngineInterfaceDefault::GetFontMetrics(h);
    }
    int GetStringWidth(Rml::FontFaceHandle h, Rml::StringView s, const Rml::TextShapingContext& c, Rml::Character prior) override {
        const Face* f = mine(h);
        if (!f) return FontEngineInterfaceDefault::GetStringWidth(h, s, c, prior);
        float w = 0;
        for (auto it = Rml::StringIteratorU8(s); it; ++it) w += static_cast<float>(f->cell) + c.letter_spacing;
        return static_cast<int>(w);
    }
    int GenerateString(Rml::RenderManager& rm, Rml::FontFaceHandle h, Rml::FontEffectsHandle fx, Rml::StringView s, Rml::Vector2f at,
                       Rml::ColourbPremultiplied colour, float opacity, const Rml::TextShapingContext& c, Rml::TexturedMeshList& out) override {
        Face* f = mine(h);
        if (!f) return FontEngineInterfaceDefault::GenerateString(rm, h, fx, s, at, colour, opacity, c, out);
        if (!f->texture)
            f->texture = rm.MakeCallbackTexture([f](const Rml::CallbackTextureInterface& t) {
                return t.GenerateTexture({reinterpret_cast<const Rml::byte*>(f->picture.rgba.data()), f->picture.rgba.size()},
                                         {static_cast<int>(f->picture.w), static_cast<int>(f->picture.h)});
            });
        out.resize(1);  // the lines of one text come here in turn, into the same mesh
        // Glyphs carry their own shades: the text's colour only tints them, at full brightness.
        if (const int top = std::max({colour.red, colour.green, colour.blue}); top > 0)
            for (int k = 0; k < 3; k++) colour[k] = static_cast<Rml::byte>(colour[k] * colour.alpha / top);
        out[0].texture = f->texture;
        const float cell = static_cast<float>(f->cell), top = std::round(at.y - f->metrics.ascent);
        float x = 0;
        for (auto it = Rml::StringIteratorU8(s); it; ++it) {
            const unsigned char g = charsetGlyph(static_cast<char32_t>(*it));
            const float u = (g & 15) / 16.f, v = (g >> 4) / 16.f;
            if (g != ' ')
                Rml::MeshUtilities::GenerateQuad(out[0].mesh, {std::round(at.x + x), top}, {cell, cell}, colour, {u, v}, {u + 1 / 16.f, v + 1 / 16.f});
            x += cell + c.letter_spacing;
        }
        return static_cast<int>(x);
    }
    int GetVersion(Rml::FontFaceHandle h) override { return mine(h) ? 1 : FontEngineInterfaceDefault::GetVersion(h); }
};

CharsetFont::CharsetFont() : engine_(std::make_unique<Engine>()) {}
CharsetFont::~CharsetFont() = default;
Rml::FontEngineInterface* CharsetFont::engine() { return engine_.get(); }
void CharsetFont::setMenu(Picture p) { engine_->menu = std::move(p); }
std::string CharsetFont::set(Picture p) {
    engine_->picture = std::move(p);
    return engine_->family = "charset" + std::to_string(++engine_->sets);
}

}  // namespace qw

// Bitmap font for the 2D overlay: FreeType rasterizes Latin-1 glyphs of one TTF at one pixel size
// into a single premultiplied atlas texture; text becomes overlay quads.
#pragma once
#include <cstdint>
#include <string>
#include <vector>

#include "render/renderer.h"
#include "world/picture.h"

namespace qw {

class Font {
public:
    // Loads `path` at `pixelSize` and uploads the atlas through the renderer. ok() false with error() otherwise.
    Font(Renderer& r, const std::string& path, int pixelSize);
    ~Font();
    Font(const Font&) = delete;
    Font& operator=(const Font&) = delete;
    bool ok() const { return texture_ >= 0; }
    const std::string& error() const { return error_; }
    int lineHeight() const { return lineHeight_; }
    float width(const std::string& utf8) const;
    // Appends quads for `utf8` with the top-left of the line box at (x, y). Unknown characters become '?'.
    void draw(Overlay& o, float x, float y, const std::string& utf8, const uint8_t rgba[4]) const;
    int texture() const { return texture_; }

private:
    struct Glyph { float u0, v0, u1, v1; int w, h, left, top; float advance; };
    Renderer& r_;
    std::vector<Glyph> glyphs_;  // index = Latin-1 code point
    int texture_ = -1, lineHeight_ = 0, ascent_ = 0;
    std::string error_;
};

// Decodes UTF-8 into Latin-1 code points (anything above U+00FF or malformed becomes '?').
std::vector<uint8_t> latin1(const std::string& utf8);

// WORDS in brass on a plate of dark stone with a brass edge, W x H points, as large as fits. Empty without the font.
Picture platePicture(const std::string& font, const std::string& words, uint32_t w, uint32_t h);

// The first readable font of the usual system ones (DejaVu on Linux, Segoe UI on Windows); empty if none.
std::string defaultFontPath();
std::string uiFontPath();

}  // namespace qw

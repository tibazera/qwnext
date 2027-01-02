// Quake charsets as a font of RmlUi: a picture of 16x16 glyphs, the families "charset1", "charset2"... one for each picture set. Every other family goes to RmlUi's
// own engine.
#pragma once
#include <memory>
#include <string>

#include "world/picture.h"

namespace Rml { class FontEngineInterface; }

namespace qw {

class CharsetFont {
public:
    CharsetFont();
    ~CharsetFont();
    Rml::FontEngineInterface* engine();
    void setMenu(Picture p);  // the family "Quake"; once, before a document uses it
    std::string set(Picture p);  // rgba with real transparency; returns the family that draws it

private:
    struct Engine;
    std::unique_ptr<Engine> engine_;
};

// The glyph a code point takes: ASCII as it is, accents without the accent (charsets have none), '?' for the rest.
unsigned char charsetGlyph(char32_t c);

// The picture with glyphs of `cell` pixels: averaged down, or each pixel repeated up. Premultiplied.
Picture charsetAt(const Picture& p, int cell);

}  // namespace qw

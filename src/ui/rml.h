// RmlUi backend: RmlUi documents are drawn into a qw::Overlay, which the renderer composites on top of the scene.
#pragma once

#include <functional>
#include <memory>
#include <optional>
#include <string>
#include <unordered_map>

#include "render/renderer.h"
#include "world/picture.h"

namespace Rml { class Context; }

namespace qw {

// Owns RmlUi (one process-wide instance) and one context the size of the window.
class RmlUi {
public:
    // fontFile: a TTF loaded as the default face. fontsDir: the bundled ui/fonts (Oxanium, CJK fallback), "" for none.
    // Returns nullptr and fills err on failure.
    static std::unique_ptr<RmlUi> create(Renderer& r, const std::string& fontFile, int width, int height, std::string& err,
                                         const std::string& fontsDir = "");
    ~RmlUi();
    Rml::Context& context();
    void resize(int width, int height);
    // Lays out and draws the visible documents into `out` (appended), for this frame.
    void render(Overlay& out);
    // The drawing of the last render() once more. False when the window or a picture it shows changed since: render() then.
    bool again(Overlay& out);
    bool fresh(double seconds) const;  // again() would do, and the drawing is not older than that
    // Source text (Portuguese) -> shown text, applied by RmlUi to document text as it loads; empty = as written.
    // Documents loaded before a change keep their text: reload them.
    // Pictures named "game:PATH" in a document come from the game's files through this.
    // "wad:NAME" and "wad0:NAME": pictures of the status bar, new ones allowed and the game's own.
    void setPictures(std::function<std::optional<Picture>(const std::string&, bool)> read);
    void setFiles(std::function<std::optional<std::vector<uint8_t>>(const std::string&)> read);
    // Files that a page will show as "game:PATH", decoded on another thread so that opening it does not stop the game.
    // Those higher than most rows are made smaller by a whole number; 0 = as they are.
    void prefetch(std::vector<std::pair<std::string, std::vector<uint8_t>>> files, int most);
    int color() const;
    bool setLook(int rgb, int size);  // color, and size of the letters in percent, of the documents and style sheets loaded from now on (ui/tint.h); false: it was that already
    void setMenuCharset(Picture p);
    std::string setCharset(Picture p);  // the font family that draws it
    void setTranslations(std::unordered_map<std::string, std::string> table);

private:
    RmlUi() = default;
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

}  // namespace qw

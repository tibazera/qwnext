// RmlUi backend: RmlUi documents are drawn into a qw::Overlay, which the renderer composites on top of the scene.
#pragma once

#include <memory>
#include <string>
#include <unordered_map>

#include "render/renderer.h"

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
    // Source text (Portuguese) -> shown text, applied by RmlUi to document text as it loads; empty = as written.
    // Documents loaded before a change keep their text: reload them.
    void setTranslations(std::unordered_map<std::string, std::string> table);

private:
    RmlUi() = default;
    struct Impl;
    std::unique_ptr<Impl> impl_;
};

}  // namespace qw

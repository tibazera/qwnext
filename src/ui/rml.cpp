#include "ui/rml.h"

#include <RmlUi/Core.h>

#include <chrono>
#include <cstdio>
#include <unordered_map>
#include <vector>

namespace qw {
namespace {

// Geometry compiled once by RmlUi and replayed into the frame's overlay.
struct Geometry {
    std::vector<OverlayVertex> vertices;
    std::vector<uint32_t> indices;
};

class RenderBackend final : public Rml::RenderInterface {
public:
    explicit RenderBackend(Renderer& r) : r_(r) {}
    Overlay* out = nullptr;  // the overlay being filled this frame

    Rml::CompiledGeometryHandle CompileGeometry(Rml::Span<const Rml::Vertex> v, Rml::Span<const int> idx) override {
        auto* g = new Geometry;
        g->vertices.reserve(v.size());
        for (const Rml::Vertex& x : v)
            g->vertices.push_back({{x.position.x, x.position.y}, {x.colour.red, x.colour.green, x.colour.blue, x.colour.alpha},
                                   {x.tex_coord.x, x.tex_coord.y}});
        g->indices.assign(idx.begin(), idx.end());
        return reinterpret_cast<Rml::CompiledGeometryHandle>(g);
    }
    void RenderGeometry(Rml::CompiledGeometryHandle h, Rml::Vector2f t, Rml::TextureHandle tex) override {
        if (!out) return;
        const auto* g = reinterpret_cast<const Geometry*>(h);
        const auto base = static_cast<uint32_t>(out->vertices.size());
        OverlayDraw d;
        d.firstIndex = static_cast<uint32_t>(out->indices.size());
        d.indexCount = static_cast<uint32_t>(g->indices.size());
        d.texture = tex ? static_cast<int>(tex) - 1 : -1;
        d.translate[0] = t.x;
        d.translate[1] = t.y;
        d.scissor = scissor_;
        for (int k = 0; k < 4; k++) d.clip[k] = clip_[k];
        out->vertices.insert(out->vertices.end(), g->vertices.begin(), g->vertices.end());
        for (uint32_t i : g->indices) out->indices.push_back(base + i);
        out->draws.push_back(d);
    }
    void ReleaseGeometry(Rml::CompiledGeometryHandle h) override { delete reinterpret_cast<Geometry*>(h); }

    // ponytail: no image decoder yet; documents use colours, borders, gradients and text. Add stb_image when art needs it.
    Rml::TextureHandle LoadTexture(Rml::Vector2i&, const Rml::String& source) override {
        Rml::Log::Message(Rml::Log::LT_WARNING, "image textures are not supported yet: %s", source.c_str());
        return 0;
    }
    Rml::TextureHandle GenerateTexture(Rml::Span<const Rml::byte> src, Rml::Vector2i dim) override {
        std::string err;
        const int h = r_.createOverlayTexture(src.data(), static_cast<uint32_t>(dim.x), static_cast<uint32_t>(dim.y), err);
        if (h < 0) {
            Rml::Log::Message(Rml::Log::LT_ERROR, "texture: %s", err.c_str());
            return 0;
        }
        return static_cast<Rml::TextureHandle>(h) + 1;  // 0 means "no texture" to RmlUi
    }
    void ReleaseTexture(Rml::TextureHandle t) override {
        if (t) r_.releaseOverlayTexture(static_cast<int>(t) - 1);
    }
    void EnableScissorRegion(bool enable) override { scissor_ = enable; }
    void SetScissorRegion(Rml::Rectanglei r) override {
        clip_[0] = r.Left();
        clip_[1] = r.Top();
        clip_[2] = r.Width();
        clip_[3] = r.Height();
    }

private:
    Renderer& r_;
    bool scissor_ = false;
    int clip_[4] = {0, 0, 0, 0};
};

class SystemBackend final : public Rml::SystemInterface {
public:
    double GetElapsedTime() override {
        return std::chrono::duration<double>(std::chrono::steady_clock::now() - start_).count();
    }
    bool LogMessage(Rml::Log::Type type, const Rml::String& message) override {
        if (type <= Rml::Log::LT_WARNING) std::fprintf(stderr, "rmlui: %s\n", message.c_str());
        return true;
    }

private:
    std::chrono::steady_clock::time_point start_ = std::chrono::steady_clock::now();
};

}  // namespace

struct RmlUi::Impl {
    std::unique_ptr<RenderBackend> render;
    SystemBackend system;
    Rml::Context* context = nullptr;
};

std::unique_ptr<RmlUi> RmlUi::create(Renderer& r, const std::string& fontFile, int width, int height, std::string& err,
                                     const std::string& fontsDir) {
    std::unique_ptr<RmlUi> ui(new RmlUi);
    ui->impl_ = std::make_unique<Impl>();
    ui->impl_->render = std::make_unique<RenderBackend>(r);
    Rml::SetRenderInterface(ui->impl_->render.get());
    Rml::SetSystemInterface(&ui->impl_->system);
    if (!Rml::Initialise()) {
        err = "RmlUi failed to initialise";
        return nullptr;
    }
    // First as "DejaVu Sans" (the family base.rcss asks for) with fallback on, so its glyphs back Oxanium too. Then under
    // its own family for stylesheets that name it; for DejaVu itself that second one duplicates and RmlUi keeps the first.
    if (!Rml::LoadFontFace(fontFile, "DejaVu Sans", Rml::Style::FontStyle::Normal, Rml::Style::FontWeight::Auto, true)) {
        Rml::Shutdown();
        err = "RmlUi cannot load font " + fontFile;
        return nullptr;
    }
    Rml::LoadFontFace(fontFile, false);
    // Bundled faces from the UI folder: Oxanium (titles, OFL) and Droid Sans Fallback (CJK and other scripts the main
    // font lacks, Apache 2.0; fallback faces are searched for any glyph a font-family does not have). Without the
    // Oxanium file, the main font is registered under that family name, so titles never render blank.
    if (fontsDir.empty() || !Rml::LoadFontFace(fontsDir + "/Oxanium.ttf", false))
        Rml::LoadFontFace(fontFile, "Oxanium", Rml::Style::FontStyle::Normal);
    if (!fontsDir.empty()) Rml::LoadFontFace(fontsDir + "/DroidSansFallbackFull.ttf", true);
    ui->impl_->context = Rml::CreateContext("main", {width, height});
    if (!ui->impl_->context) {
        Rml::Shutdown();
        err = "RmlUi cannot create a context";
        return nullptr;
    }
    return ui;
}

RmlUi::~RmlUi() {
    if (impl_ && impl_->context) Rml::Shutdown();  // releases documents, geometry and textures through the backend
}

Rml::Context& RmlUi::context() { return *impl_->context; }

void RmlUi::resize(int width, int height) { impl_->context->SetDimensions({width, height}); }

void RmlUi::render(Overlay& out) {
    impl_->context->Update();
    impl_->render->out = &out;
    impl_->context->Render();
    impl_->render->out = nullptr;
}

}  // namespace qw

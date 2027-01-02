#include "ui/rml.h"

#include "ui/charset.h"
#include "ui/tint.h"

#include <mutex>
#include <map>
#include <future>
#include <atomic>
#include <RmlUi/Core.h>
#include <RmlUi/Core/FileInterface.h>
#include <RmlUi/Core/DecorationTypes.h>

#include <stb_image.h>

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdio>
#include <cstring>
#include <unordered_map>
#include <vector>

namespace qw {
namespace {

// Geometry compiled once by RmlUi and replayed into the frame's overlay.
struct Geometry {
    std::vector<OverlayVertex> vertices;
    std::vector<uint32_t> indices;
};

// A compiled gradient: the shape for the fragment shader plus its colour ramp texture (overlay handle).
struct Shader {
    float mode[4] = {0, 0, 0, 1};
    float geo[4] = {0, 0, 0, 0};
    int ramp = -1;
};

class RenderBackend final : public Rml::RenderInterface {
public:
    explicit RenderBackend(Renderer& r) : r_(r) {}
    std::function<std::optional<std::vector<uint8_t>>(const std::string&)> files;
    std::function<std::optional<Picture>(const std::string&, bool)> pictures;
    Overlay* out = nullptr;  // the overlay being filled this frame
    bool stale = true;       // the last drawing may name a texture that is gone
    ~RenderBackend() override { stop_ = true; }

    void prefetch(std::vector<std::pair<std::string, std::vector<uint8_t>>> list, int most) {
        decoding_.push_back(std::async(std::launch::async, [this, list = std::move(list), most] {
            for (const auto& [name, bytes] : list) {
                if (stop_) return;
                Picture p = decoded(stbi_load_from_memory, most, bytes.data(), static_cast<int>(bytes.size()));
                const std::lock_guard<std::mutex> lock(mutex_);
                if (p.w) ahead_["game:" + name] = std::move(p);
            }
        }));
    }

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
        OverlayDraw d;
        d.texture = tex ? static_cast<int>(tex) - 1 : -1;
        emit(reinterpret_cast<const Geometry*>(h), t, d);
    }
    void ReleaseGeometry(Rml::CompiledGeometryHandle h) override { delete reinterpret_cast<Geometry*>(h); }

    // PNG/JPG/TGA/BMP through stb_image, premultiplied for the overlay's blend.
    bool tiles_ = false;
    Rml::TextureHandle LoadTexture(Rml::Vector2i& dim, const Rml::String& source) override {
        if (source.rfind("wad", 0) == 0) {
            const size_t colon = source.find(':');
            auto p = pictures ? pictures(source.substr(colon + 1), colon == 3) : std::nullopt;
            if (!p) return 0;
            for (size_t i = 0; i < p->rgba.size(); i += 4)
                for (size_t c = 0; c < 3; c++) p->rgba[i + c] = static_cast<uint8_t>((p->rgba[i + c] * p->rgba[i + 3] + 127) / 255);
            dim = {static_cast<int>(p->w), static_cast<int>(p->h)};
            return GenerateTexture({p->rgba.data(), p->rgba.size()}, dim);
        }
        Picture p;
        {
            const std::lock_guard<std::mutex> lock(mutex_);
            if (const auto it = ahead_.find(source); it != ahead_.end()) p = std::move(it->second), ahead_.erase(it);
        }
        if (p.w) {}
        else if (source.rfind("game:", 0) == 0) {
            if (const auto b = files ? files(source.substr(5)) : std::nullopt) p = decoded(stbi_load_from_memory, 0, b->data(), static_cast<int>(b->size()));
        } else p = decoded(stbi_load, 0, source.c_str());
        if (!p.w) {
            Rml::Log::Message(Rml::Log::LT_WARNING, "image %s: %s", source.c_str(), stbi_failure_reason());
            return 0;
        }
        dim = {static_cast<int>(p.w), static_cast<int>(p.h)};
        tiles_ = source.ends_with("-tile.png");  // drawn again and again: image(NAME-tile.png repeat)
        const Rml::TextureHandle made = GenerateTexture({p.rgba.data(), p.rgba.size()}, dim);
        tiles_ = false;
        return made;
    }
    // Premultiplied, and made smaller to at most `most` rows (0 = as it is); empty when it cannot be read.
    template <class Load, class... From>
    static Picture decoded(Load load, int most, From... from) {
        int w = 0, h = 0, n = 0;
        Picture p;
        stbi_uc* px = load(from..., &w, &h, &n, 4);
        if (!px) return p;
        const size_t by = most > 0 && h > most ? static_cast<size_t>((h + most - 1) / most) : 1, wide = static_cast<size_t>(w);
        p.w = static_cast<uint32_t>(std::max<size_t>(1, wide / by));
        p.h = static_cast<uint32_t>(static_cast<size_t>(h) / by);
        p.rgba.resize(size_t{p.w} * p.h * 4);
        const size_t across = std::min(by, wide);
        for (size_t y = 0; y < p.h; y++)
            for (size_t x = 0; x < p.w; x++) {
                size_t sum[4] = {};
                for (size_t j = 0; j < by; j++)
                    for (size_t i = 0; i < across; i++) {
                        const stbi_uc* q = px + ((y * by + j) * wide + x * by + i) * 4;
                        for (int c = 0; c < 3; c++) sum[c] += static_cast<size_t>((q[c] * q[3] + 127) / 255);
                        sum[3] += q[3];
                    }
                for (size_t c = 0; c < 4; c++) p.rgba[(y * p.w + x) * 4 + c] = static_cast<uint8_t>(sum[c] / (by * across));
            }
        stbi_image_free(px);
        return p;
    }
    Rml::TextureHandle GenerateTexture(Rml::Span<const Rml::byte> src, Rml::Vector2i dim) override {
        std::string err;
        const int h = r_.createOverlayTexture(src.data(), static_cast<uint32_t>(dim.x), static_cast<uint32_t>(dim.y), err, tiles_);
        if (h < 0) {
            Rml::Log::Message(Rml::Log::LT_ERROR, "texture: %s", err.c_str());
            return 0;
        }
        return static_cast<Rml::TextureHandle>(h) + 1;  // 0 means "no texture" to RmlUi
    }
    void ReleaseTexture(Rml::TextureHandle t) override {
        if (t) r_.releaseOverlayTexture(static_cast<int>(t) - 1);
        stale = true;
    }
    void EnableScissorRegion(bool enable) override { scissor_ = enable; }
    void SetScissorRegion(Rml::Rectanglei r) override {
        clip_[0] = r.Left();
        clip_[1] = r.Top();
        clip_[2] = r.Width();
        clip_[3] = r.Height();
    }

    void SetTransform(const Rml::Matrix4f* m) override {
        hasTransform_ = m != nullptr;
        if (m) transform_ = *m;
    }

    // How RmlUi cuts overflow under a transform.
    // ponytail: the box around the mask, right for moved and scaled boxes with square corners; a stencil if one ever turns.
    void EnableClipMask(bool enable) override { mask_ = enable; }
    void RenderToClipMask(Rml::ClipMaskOperation op, Rml::CompiledGeometryHandle h, Rml::Vector2f t) override {
        const auto* g = reinterpret_cast<const Geometry*>(h);
        if (op == Rml::ClipMaskOperation::SetInverse || g->vertices.empty()) return;
        float lo[2] = {1e9f, 1e9f}, hi[2] = {-1e9f, -1e9f};
        for (OverlayVertex v : g->vertices) {
            v.pos[0] += t.x, v.pos[1] += t.y;
            if (hasTransform_) project(v);
            for (int k = 0; k < 2; k++) lo[k] = std::min(lo[k], v.pos[k]), hi[k] = std::max(hi[k], v.pos[k]);
        }
        const int box[4] = {static_cast<int>(std::floor(lo[0])), static_cast<int>(std::floor(lo[1])), static_cast<int>(std::ceil(hi[0])), static_cast<int>(std::ceil(hi[1]))};
        const bool within = op == Rml::ClipMaskOperation::Intersect;
        for (int k = 0; k < 4; k++) maskBox_[k] = !within ? box[k] : k < 2 ? std::max(maskBox_[k], box[k]) : std::min(maskBox_[k], box[k]);
    }

    // linear-gradient, radial-gradient, conic-gradient (and their repeating forms), evaluated per pixel in ui.frag.
    Rml::CompiledShaderHandle CompileShader(const Rml::String& name, const Rml::Dictionary& p) override {
        auto get = [&](const char* k) -> const Rml::Variant* {
            auto it = p.find(k);
            return it == p.end() ? nullptr : &it->second;
        };
        const Rml::Variant* stopsV = get("color_stop_list");
        if (!stopsV) return 0;
        const auto& stops = stopsV->GetReference<Rml::ColorStopList>();
        if (stops.empty()) return 0;
        auto* sh = new Shader;
        if (name == "linear-gradient") {
            const auto p0 = get("p0")->Get<Rml::Vector2f>(), p1 = get("p1")->Get<Rml::Vector2f>();
            sh->mode[0] = 1;
            sh->geo[0] = p0.x; sh->geo[1] = p0.y; sh->geo[2] = p1.x - p0.x; sh->geo[3] = p1.y - p0.y;
        } else if (name == "radial-gradient") {
            const auto c = get("center")->Get<Rml::Vector2f>(), r = get("radius")->Get<Rml::Vector2f>();
            sh->mode[0] = 2;
            sh->geo[0] = c.x; sh->geo[1] = c.y; sh->geo[2] = r.x; sh->geo[3] = r.y;
        } else if (name == "conic-gradient") {
            const auto c = get("center")->Get<Rml::Vector2f>();
            sh->mode[0] = 3;
            sh->geo[0] = c.x; sh->geo[1] = c.y; sh->geo[2] = get("angle")->Get<float>();
        } else {
            delete sh;
            return 0;
        }
        if (const auto* rep = get("repeating")) sh->mode[1] = rep->Get<bool>() ? 1.f : 0.f;
        // Ramp over [first stop, last stop]; the shader maps t into it.
        const float s0 = stops.front().position.number, s1 = stops.back().position.number;
        sh->mode[2] = s0;
        sh->mode[3] = std::max(s1 - s0, 1e-4f);
        uint8_t ramp[256 * 4];
        for (int i = 0; i < 256; i++) {
            const float t = s0 + (s1 - s0) * (i / 255.f);
            size_t k = 0;
            while (k + 1 < stops.size() && stops[k + 1].position.number < t) k++;
            const auto& a = stops[k];
            const auto& b = stops[std::min(k + 1, stops.size() - 1)];
            const float span = b.position.number - a.position.number;
            const float f = span > 1e-6f ? std::clamp((t - a.position.number) / span, 0.f, 1.f) : (t >= b.position.number ? 1.f : 0.f);
            ramp[i * 4 + 0] = uint8_t(a.color.red + (b.color.red - a.color.red) * f + 0.5f);
            ramp[i * 4 + 1] = uint8_t(a.color.green + (b.color.green - a.color.green) * f + 0.5f);
            ramp[i * 4 + 2] = uint8_t(a.color.blue + (b.color.blue - a.color.blue) * f + 0.5f);
            ramp[i * 4 + 3] = uint8_t(a.color.alpha + (b.color.alpha - a.color.alpha) * f + 0.5f);
        }
        std::string err;
        sh->ramp = r_.createOverlayTexture(ramp, 256, 1, err);
        if (sh->ramp < 0) {
            Rml::Log::Message(Rml::Log::LT_ERROR, "gradient: %s", err.c_str());
            delete sh;
            return 0;
        }
        return reinterpret_cast<Rml::CompiledShaderHandle>(sh);
    }
    void RenderShader(Rml::CompiledShaderHandle s, Rml::CompiledGeometryHandle h, Rml::Vector2f t, Rml::TextureHandle) override {
        const auto* sh = reinterpret_cast<const Shader*>(s);
        OverlayDraw d;
        d.texture = sh->ramp;
        for (int k = 0; k < 4; k++) d.mode[k] = sh->mode[k], d.geo[k] = sh->geo[k];
        emit(reinterpret_cast<const Geometry*>(h), t, d);
    }
    void ReleaseShader(Rml::CompiledShaderHandle s) override {
        auto* sh = reinterpret_cast<Shader*>(s);
        r_.releaseOverlayTexture(sh->ramp);
        stale = true;
        delete sh;
    }

private:
    // Appends geometry to the frame's overlay. Under a transform the vertices are projected here on the CPU
    // (translation folded in), so the overlay pipeline stays 2D.
    // ponytail: gradients keep untransformed coordinates; a rotated gradient box shades as if unrotated.
    void emit(const Geometry* g, Rml::Vector2f t, OverlayDraw d) {
        if (!out) return;
        const auto base = static_cast<uint32_t>(out->vertices.size());
        d.firstIndex = static_cast<uint32_t>(out->indices.size());
        d.indexCount = static_cast<uint32_t>(g->indices.size());
        d.scissor = scissor_;
        for (int k = 0; k < 4; k++) d.clip[k] = clip_[k];
        if (mask_) {
            const int x = scissor_ ? std::max(clip_[0], maskBox_[0]) : maskBox_[0], y = scissor_ ? std::max(clip_[1], maskBox_[1]) : maskBox_[1];
            const int r = scissor_ ? std::min(clip_[0] + clip_[2], maskBox_[2]) : maskBox_[2], b = scissor_ ? std::min(clip_[1] + clip_[3], maskBox_[3]) : maskBox_[3];
            d.scissor = true;
            d.clip[0] = x, d.clip[1] = y, d.clip[2] = std::max(0, r - x), d.clip[3] = std::max(0, b - y);
        }
        if (hasTransform_ && d.mode[0] == 0) {
            for (OverlayVertex v : g->vertices) {
                v.pos[0] += t.x, v.pos[1] += t.y;
                project(v);
                out->vertices.push_back(v);
            }
        } else {
            d.translate[0] = t.x;
            d.translate[1] = t.y;
            out->vertices.insert(out->vertices.end(), g->vertices.begin(), g->vertices.end());
        }
        for (uint32_t i : g->indices) out->indices.push_back(base + i);
        out->draws.push_back(d);
    }

    void project(OverlayVertex& v) const {
        const Rml::Vector4f q = transform_ * Rml::Vector4f(v.pos[0], v.pos[1], 0, 1);
        const float w = std::abs(q.w) > 1e-6f ? q.w : 1e-6f;
        v.pos[0] = q.x / w;
        v.pos[1] = q.y / w;
    }

    Renderer& r_;
    std::atomic<bool> stop_{false};
    std::mutex mutex_;  // guards ahead_
    std::map<std::string, Picture> ahead_;
    std::vector<std::future<void>> decoding_;  // last: they use the members above
    bool mask_ = false;
    int maskBox_[4] = {0, 0, 0, 0};  // left, top, right, bottom
    bool hasTransform_ = false;
    Rml::Matrix4f transform_;
    bool scissor_ = false;
    int clip_[4] = {0, 0, 0, 0};
};

// Files of the interface, read whole; documents and style sheets come in the color of the menu.
class FileBackend final : public Rml::FileInterface {
public:
    int color = kMenuBlue, size = 100;
    Rml::FileHandle Open(const Rml::String& path) override {
        FILE* f = std::fopen(path.c_str(), "rb");
        if (!f) return 0;
        auto* o = new Opened;
        char b[16384];
        for (size_t n; (n = std::fread(b, 1, sizeof b, f)) > 0;) o->data.append(b, n);
        std::fclose(f);
        if ((path.ends_with(".rml") && !path.ends_with("broadcast.rml")) || path.ends_with(".rcss")) {  // the broadcast has the colors of the teams
            const auto is = [&](const char* name) { return path.ends_with(name); };
            o->data = tinted(std::move(o->data), color);
            if (!is("hud.rml") && !is("hud.rcss") && !is("console.rml") && !is("viewer.rml")) o->data = sized(std::move(o->data), size);  // what is over the game has sizes of its own
        }
        return reinterpret_cast<Rml::FileHandle>(o);
    }
    void Close(Rml::FileHandle h) override { delete of(h); }
    size_t Read(void* to, size_t size, Rml::FileHandle h) override {
        Opened& o = *of(h);
        size = std::min(size, o.data.size() - o.at);
        std::memcpy(to, o.data.data() + o.at, size);
        o.at += size;
        return size;
    }
    bool Seek(Rml::FileHandle h, long offset, int origin) override {
        Opened& o = *of(h);
        const long long at = offset + static_cast<long long>(origin == SEEK_SET ? 0 : origin == SEEK_CUR ? o.at : o.data.size());
        if (at < 0 || at > static_cast<long long>(o.data.size())) return false;
        o.at = static_cast<size_t>(at);
        return true;
    }
    size_t Tell(Rml::FileHandle h) override { return of(h)->at; }

private:
    struct Opened { std::string data; size_t at = 0; };
    static Opened* of(Rml::FileHandle h) { return reinterpret_cast<Opened*>(h); }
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
    void JoinPath(Rml::String& out, const Rml::String& document, const Rml::String& path) override {
        if (path.rfind("game:", 0) == 0 || path.rfind("wad:", 0) == 0 || path.rfind("wad0:", 0) == 0) out = path;
        else SystemInterface::JoinPath(out, document, path);
    }
    int TranslateString(Rml::String& out, const Rml::String& in) override {
        if (in.starts_with("\xE2\x81\xA0")) {  // U+2060 before it in the .rml: a name somebody chose, never a word of ours
            out = in.find("{{") == std::string::npos ? in.substr(3) : in;  // the document as it loads: the mark stays for when the value is in
            return 0;
        }
        if (in.starts_with("\xE2\x81\xA1")) {  // U+2061: in capitals, once translated; text-transform knows only a to z
            if (in.find("{{") != std::string::npos) { out = in; return 0; }  // the mark stays for when the value is in
            const int n = TranslateString(out, in.substr(3));
            for (size_t i = 0; i < out.size(); i++) {
                const auto c = static_cast<unsigned char>(out[i]);
                if (c >= 'a' && c <= 'z') out[i] = static_cast<char>(c - 32);
                else if (i && out[i - 1] == '\xC3' && c >= 0xA0 && c <= 0xBE && c != 0xB7) out[i] = static_cast<char>(c - 32);
            }
            return n;
        }
        const auto it = translations.find(in);
        if (it == translations.end()) {
            out = in;
            return 0;
        }
        out = it->second;
        return 1;
    }
    std::unordered_map<std::string, std::string> translations;

private:
    std::chrono::steady_clock::time_point start_ = std::chrono::steady_clock::now();
};

}  // namespace

struct RmlUi::Impl {
    CharsetFont charset;
    std::unique_ptr<RenderBackend> render;
    SystemBackend system;
    FileBackend disk;
    Rml::Context* context = nullptr;
    Overlay last;  // what render() drew, its indices from 0
    std::chrono::steady_clock::time_point lastAt;
    void append(Overlay& out) const {
        const auto vertex = static_cast<uint32_t>(out.vertices.size()), index = static_cast<uint32_t>(out.indices.size());
        out.vertices.insert(out.vertices.end(), last.vertices.begin(), last.vertices.end());
        out.indices.reserve(out.indices.size() + last.indices.size());
        for (const uint32_t i : last.indices) out.indices.push_back(vertex + i);
        for (OverlayDraw d : last.draws) d.firstIndex += index, out.draws.push_back(d);
    }
};

std::unique_ptr<RmlUi> RmlUi::create(Renderer& r, const std::string& fontFile, int width, int height, std::string& err,
                                     const std::string& fontsDir) {
    std::unique_ptr<RmlUi> ui(new RmlUi);
    ui->impl_ = std::make_unique<Impl>();
    ui->impl_->render = std::make_unique<RenderBackend>(r);
    Rml::SetRenderInterface(ui->impl_->render.get());
    Rml::SetSystemInterface(&ui->impl_->system);
    Rml::SetFileInterface(&ui->impl_->disk);
    Rml::SetFontEngineInterface(ui->impl_->charset.engine());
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
    if (!fontsDir.empty()) {  // of the broadcast HUD
        Rml::LoadFontFace(fontsDir + "/SairaStencilOne.ttf", "Saira Stencil One", Rml::Style::FontStyle::Normal);  // the Industrial menu
        Rml::LoadFontFace(fontsDir + "/SairaCondensed-Bold.ttf", "Saira Condensed", Rml::Style::FontStyle::Normal, Rml::Style::FontWeight::Bold);
        Rml::LoadFontFace(fontsDir + "/SairaCondensed-Black.ttf", "Saira Condensed", Rml::Style::FontStyle::Normal, static_cast<Rml::Style::FontWeight>(900));
    }
    if (!fontsDir.empty()) Rml::LoadFontFace(fontsDir + "/DroidSansFallbackFull.ttf", true);
    ui->impl_->context = Rml::CreateContext("main", {width, height});
    if (!ui->impl_->context) {
        Rml::Shutdown();
        err = "RmlUi cannot create a context";
        return nullptr;
    }
    ui->resize(width, height);
    return ui;
}

RmlUi::~RmlUi() {
    if (impl_ && impl_->context) Rml::Shutdown();  // releases documents, geometry and textures through the backend
}

Rml::Context& RmlUi::context() { return *impl_->context; }

void RmlUi::setPictures(std::function<std::optional<Picture>(const std::string&, bool)> read) { impl_->render->pictures = std::move(read); }
void RmlUi::prefetch(std::vector<std::pair<std::string, std::vector<uint8_t>>> files, int most) { impl_->render->prefetch(std::move(files), most); }
void RmlUi::setFiles(std::function<std::optional<std::vector<uint8_t>>(const std::string&)> read) { impl_->render->files = std::move(read); }

int RmlUi::color() const { return impl_->disk.color; }
bool RmlUi::setLook(int rgb, int size) {
    if (impl_->disk.color == rgb && impl_->disk.size == size) return false;
    impl_->disk.color = rgb, impl_->disk.size = size;
    return true;
}

void RmlUi::setMenuCharset(Picture p) { impl_->charset.setMenu(std::move(p)); }
std::string RmlUi::setCharset(Picture p) { return impl_->charset.set(std::move(p)); }

void RmlUi::setTranslations(std::unordered_map<std::string, std::string> table) { impl_->system.translations = std::move(table); }

// A dp is one pixel at 1080 lines and follows the window, so everything keeps its share of the screen at 1440p and 4K.
// Tall windows go by the width; below three quarters the text could not be read.
static float dpRatio(int width, int height) { return std::max(std::min(static_cast<float>(height) / 1080, static_cast<float>(width) / 1440), 0.75f); }

void RmlUi::resize(int width, int height) {
    impl_->context->SetDimensions({width, height});
    impl_->context->SetDensityIndependentPixelRatio(dpRatio(width, height));
    impl_->render->stale = true;
}

void RmlUi::render(Overlay& out) {
    impl_->context->Update();
    impl_->last.vertices.clear(), impl_->last.indices.clear(), impl_->last.draws.clear();
    impl_->render->out = &impl_->last;
    impl_->render->stale = false;
    impl_->context->Render();
    impl_->render->out = nullptr;
    impl_->lastAt = std::chrono::steady_clock::now();
    impl_->append(out);
}

bool RmlUi::fresh(double seconds) const {
    return !impl_->render->stale && std::chrono::duration<double>(std::chrono::steady_clock::now() - impl_->lastAt).count() < seconds;
}

bool RmlUi::again(Overlay& out) {
    if (impl_->render->stale) return false;
    impl_->append(out);
    return true;
}

}  // namespace qw

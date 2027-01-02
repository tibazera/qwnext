// RmlUi behind C functions, for qwui (Rust). It lays pages out and turns them into triangles; pictures, files, words and what
// the pages say belong to the other side, which hands in `Host`. One of it at a time, on one thread. Strings are UTF-8 with a
// length; what a function receives is copied before it returns.
#include <RmlUi/Core.h>
#include <RmlUi/Core/DecorationTypes.h>
#include <RmlUi/Core/FileInterface.h>

#include <algorithm>
#include <cfloat>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <map>
#include <memory>
#include <string>
#include <vector>

#include "ui/charset.h"

extern "C" {
struct QwStr { const char* at; size_t len; };
struct QwVertex { float pos[2]; uint8_t color[4]; float uv[2]; float z; };
struct QwDraw {
    uint32_t first, count, picture;  // 0 = plain white
    float move[2];
    int32_t cut, clip[4];  // x, y, width, height when cut
    float mode[4], geo[4];  // gradients: see ui.frag
};
struct QwDrawing { const QwVertex* vertices; size_t vertexCount; const uint32_t* indices; size_t indexCount; const QwDraw* draws; size_t drawCount; };
using QwGive = void (*)(void* to, const char* bytes, size_t len);
struct QwHost {
    void* user;
    uint32_t (*load)(void*, QwStr name, int32_t* w, int32_t* h);  // 0 = there is none
    uint32_t (*make)(void*, const uint8_t* rgba, int32_t w, int32_t h);
    void (*drop)(void*, uint32_t picture);
    int32_t (*file)(void*, QwStr path, QwGive give, void* to);
    int32_t (*translate)(void*, QwStr words, QwGive give, void* to);
    void (*log)(void*, int32_t serious, QwStr what);
    void (*event)(void*, QwStr model, QwStr name, QwStr type, QwStr tag, const QwStr* args, size_t count);
    void (*typed)(void*, QwStr model, QwStr name, QwStr value);  // a control of a page changed a value
};
struct QwBox { float x, y, w, h, scroll, scrollHeight, viewHeight; };
}

namespace {

std::string str(QwStr s) { return {s.at, s.len}; }
QwStr text(const std::string& s) { return {s.data(), s.size()}; }
void give(void* to, const char* bytes, size_t len) { static_cast<std::string*>(to)->assign(bytes, len); }

struct Geometry { std::vector<QwVertex> vertices; std::vector<uint32_t> indices; };
struct Shader { float mode[4] = {0, 0, 0, 1}, geo[4] = {}; uint32_t ramp = 0; };

struct Render final : Rml::RenderInterface {
    explicit Render(const QwHost& h) : host(h) {}
    const QwHost& host;
    std::vector<QwVertex> vertices;
    std::vector<uint32_t> indices;
    std::vector<QwDraw> draws;

    Rml::CompiledGeometryHandle CompileGeometry(Rml::Span<const Rml::Vertex> v, Rml::Span<const int> idx) override {
        auto* g = new Geometry;
        g->vertices.reserve(v.size());
        for (const Rml::Vertex& x : v)
            g->vertices.push_back({{x.position.x, x.position.y}, {x.colour.red, x.colour.green, x.colour.blue, x.colour.alpha}, {x.tex_coord.x, x.tex_coord.y}, 0});
        g->indices.assign(idx.begin(), idx.end());
        return reinterpret_cast<Rml::CompiledGeometryHandle>(g);
    }
    void ReleaseGeometry(Rml::CompiledGeometryHandle h) override { delete reinterpret_cast<Geometry*>(h); }
    void RenderGeometry(Rml::CompiledGeometryHandle h, Rml::Vector2f t, Rml::TextureHandle tex) override {
        QwDraw d{};
        d.picture = static_cast<uint32_t>(tex);
        emit(*reinterpret_cast<const Geometry*>(h), t, d);
    }
    Rml::TextureHandle LoadTexture(Rml::Vector2i& dim, const Rml::String& source) override { return host.load(host.user, text(source), &dim.x, &dim.y); }
    Rml::TextureHandle GenerateTexture(Rml::Span<const Rml::byte> src, Rml::Vector2i dim) override { return host.make(host.user, src.data(), dim.x, dim.y); }
    void ReleaseTexture(Rml::TextureHandle t) override { host.drop(host.user, static_cast<uint32_t>(t)); }
    void EnableScissorRegion(bool on) override { cut = on; }
    void SetScissorRegion(Rml::Rectanglei r) override { clip[0] = r.Left(), clip[1] = r.Top(), clip[2] = r.Right(), clip[3] = r.Bottom(); }
    void SetTransform(const Rml::Matrix4f* m) override {
        turned = m != nullptr;
        if (m) transform = *m;
    }
    // ponytail: the box around the mask, right for moved and scaled boxes with square corners; a stencil if one ever turns.
    void EnableClipMask(bool on) override { masked = on; }
    void RenderToClipMask(Rml::ClipMaskOperation op, Rml::CompiledGeometryHandle h, Rml::Vector2f t) override {
        const auto& g = *reinterpret_cast<const Geometry*>(h);
        if (op == Rml::ClipMaskOperation::SetInverse || g.vertices.empty()) return;
        float lo[2] = {1e9f, 1e9f}, hi[2] = {-1e9f, -1e9f};
        for (QwVertex v : g.vertices) {
            place(v, t);
            for (int k = 0; k < 2; k++) lo[k] = std::min(lo[k], v.pos[k]), hi[k] = std::max(hi[k], v.pos[k]);
        }
        const int box[4] = {int(std::floor(lo[0])), int(std::floor(lo[1])), int(std::ceil(hi[0])), int(std::ceil(hi[1]))};
        const bool within = op == Rml::ClipMaskOperation::Intersect;
        for (int k = 0; k < 4; k++) mask[k] = !within ? box[k] : k < 2 ? std::max(mask[k], box[k]) : std::min(mask[k], box[k]);
    }
    Rml::CompiledShaderHandle CompileShader(const Rml::String& name, const Rml::Dictionary& p) override {
        const auto get = [&](const char* k) -> const Rml::Variant* { const auto it = p.find(k); return it == p.end() ? nullptr : &it->second; };
        const Rml::Variant* list = get("color_stop_list");
        if (!list) return 0;
        const auto& stops = list->GetReference<Rml::ColorStopList>();
        if (stops.empty()) return 0;
        Shader s;
        const auto two = [&](const char* k) { const Rml::Variant* v = get(k); return v ? v->Get<Rml::Vector2f>() : Rml::Vector2f(0, 0); };
        if (name == "linear-gradient") {
            const auto a = two("p0"), b = two("p1");
            s.mode[0] = 1, s.geo[0] = a.x, s.geo[1] = a.y, s.geo[2] = b.x - a.x, s.geo[3] = b.y - a.y;
        } else if (name == "radial-gradient") {
            const auto c = two("center"), r = two("radius");
            s.mode[0] = 2, s.geo[0] = c.x, s.geo[1] = c.y, s.geo[2] = r.x, s.geo[3] = r.y;
        } else if (name == "conic-gradient") {
            const auto c = two("center");
            const Rml::Variant* angle = get("angle");
            s.mode[0] = 3, s.geo[0] = c.x, s.geo[1] = c.y, s.geo[2] = angle ? angle->Get<float>() : 0;
        } else return 0;
        if (const auto* again = get("repeating")) s.mode[1] = again->Get<bool>() ? 1.f : 0.f;
        const float s0 = stops.front().position.number, s1 = stops.back().position.number;
        s.mode[2] = s0, s.mode[3] = std::max(s1 - s0, 1e-4f);
        uint8_t ramp[256 * 4];
        for (int i = 0; i < 256; i++) {
            const float t = s0 + (s1 - s0) * (static_cast<float>(i) / 255.f);
            size_t k = 0;
            while (k + 1 < stops.size() && stops[k + 1].position.number < t) k++;
            const auto &a = stops[k], &b = stops[std::min(k + 1, stops.size() - 1)];
            const float span = b.position.number - a.position.number;
            const float f = span > 1e-6f ? std::clamp((t - a.position.number) / span, 0.f, 1.f) : t >= b.position.number ? 1.f : 0.f;
            for (int c = 0; c < 4; c++) ramp[i * 4 + c] = static_cast<uint8_t>(a.color[c] + (b.color[c] - a.color[c]) * f + 0.5f);
        }
        s.ramp = host.make(host.user, ramp, 256, 1);
        return s.ramp ? reinterpret_cast<Rml::CompiledShaderHandle>(new Shader(s)) : 0;
    }
    void RenderShader(Rml::CompiledShaderHandle h, Rml::CompiledGeometryHandle g, Rml::Vector2f t, Rml::TextureHandle) override {
        const auto& s = *reinterpret_cast<const Shader*>(h);
        QwDraw d{};
        d.picture = s.ramp;
        std::copy_n(s.mode, 4, d.mode), std::copy_n(s.geo, 4, d.geo);
        emit(*reinterpret_cast<const Geometry*>(g), t, d);
    }
    void ReleaseShader(Rml::CompiledShaderHandle h) override {
        const std::unique_ptr<Shader> s(reinterpret_cast<Shader*>(h));
        host.drop(host.user, s->ramp);
    }

private:
    bool cut = false, masked = false, turned = false;
    int clip[4] = {}, mask[4] = {};  // left, top, right, bottom
    Rml::Matrix4f transform;

    void place(QwVertex& v, Rml::Vector2f t) const {
        v.pos[0] += t.x, v.pos[1] += t.y;
        if (!turned) return;
        const Rml::Vector4f q = transform * Rml::Vector4f(v.pos[0], v.pos[1], 0, 1);
        const float w = std::abs(q.w) > 1e-6f ? q.w : 1e-6f;
        v.pos[0] = q.x / w, v.pos[1] = q.y / w;
    }
    // ponytail: gradients keep the coordinates they had before a transform; a turned box shades as if it were not.
    void emit(const Geometry& g, Rml::Vector2f t, QwDraw d) {
        const auto base = static_cast<uint32_t>(vertices.size());
        d.first = static_cast<uint32_t>(indices.size()), d.count = static_cast<uint32_t>(g.indices.size());
        d.cut = cut || masked;
        if (d.cut) {
            int b[4];
            for (int k = 0; k < 4; k++) b[k] = !masked ? clip[k] : !cut ? mask[k] : k < 2 ? std::max(clip[k], mask[k]) : std::min(clip[k], mask[k]);
            d.clip[0] = b[0], d.clip[1] = b[1], d.clip[2] = std::max(0, b[2] - b[0]), d.clip[3] = std::max(0, b[3] - b[1]);
        }
        if (turned && d.mode[0] == 0) {
            for (QwVertex v : g.vertices) place(v, t), vertices.push_back(v);
        } else {
            d.move[0] = t.x, d.move[1] = t.y;
            vertices.insert(vertices.end(), g.vertices.begin(), g.vertices.end());
        }
        for (const uint32_t i : g.indices) indices.push_back(base + i);
        draws.push_back(d);
    }
};

struct Files final : Rml::FileInterface {
    explicit Files(const QwHost& h) : host(h) {}
    const QwHost& host;
    struct Opened { std::string data; size_t at = 0; };
    static Opened& of(Rml::FileHandle h) { return *reinterpret_cast<Opened*>(h); }
    Rml::FileHandle Open(const Rml::String& path) override {
        auto o = std::make_unique<Opened>();
        if (!host.file(host.user, text(path), give, &o->data)) return 0;
        return reinterpret_cast<Rml::FileHandle>(o.release());
    }
    void Close(Rml::FileHandle h) override { delete &of(h); }
    size_t Read(void* to, size_t size, Rml::FileHandle h) override {
        Opened& o = of(h);
        size = std::min(size, o.data.size() - o.at);
        std::memcpy(to, o.data.data() + o.at, size);
        o.at += size;
        return size;
    }
    bool Seek(Rml::FileHandle h, long offset, int origin) override {
        Opened& o = of(h);
        const long long at = offset + static_cast<long long>(origin == SEEK_SET ? 0 : origin == SEEK_CUR ? o.at : o.data.size());
        if (at < 0 || at > static_cast<long long>(o.data.size())) return false;
        o.at = static_cast<size_t>(at);
        return true;
    }
    size_t Tell(Rml::FileHandle h) override { return of(h).at; }
};

struct System final : Rml::SystemInterface {
    explicit System(const QwHost& h) : host(h) {}
    const QwHost& host;
    const std::chrono::steady_clock::time_point start = std::chrono::steady_clock::now();
    double fixed = -1;  // a clock of the caller's, for pictures that must come out alike
    double GetElapsedTime() override { return fixed >= 0 ? fixed : std::chrono::duration<double>(std::chrono::steady_clock::now() - start).count(); }
    bool LogMessage(Rml::Log::Type type, const Rml::String& m) override {
        if (type <= Rml::Log::LT_WARNING) host.log(host.user, type <= Rml::Log::LT_ERROR, text(m));
        return true;
    }
    void JoinPath(Rml::String& out, const Rml::String& document, const Rml::String& path) override {
        if (path.starts_with("game:") || path.starts_with("wad:") || path.starts_with("wad0:")) out = path;
        else SystemInterface::JoinPath(out, document, path);
    }
    int TranslateString(Rml::String& out, const Rml::String& in) override {
        const int n = host.translate(host.user, text(in), give, &out);
        if (!n) out = in;
        return n;
    }
};

// What a page shows: numbers, words, lists and groups with names.
struct Node {
    enum Kind : uint8_t { Bool, Int, Float, Text, List, Map } kind = Bool;
    Rml::Variant value;
    std::vector<Node> items;
    std::vector<std::string> names;  // of a Map
    struct Root* root = nullptr;     // only those at the top can be changed by a page
};
struct Root { std::string model, name; Node node; };
const QwHost* hostOfNodes = nullptr;

struct Definition final : Rml::VariableDefinition {
    explicit Definition(Rml::DataVariableType t) : VariableDefinition(t) {}
    bool Get(void* p, Rml::Variant& v) override { v = static_cast<Node*>(p)->value; return true; }
    bool Set(void* p, const Rml::Variant& v) override {
        Node& n = *static_cast<Node*>(p);
        if (!n.root || !hostOfNodes) return false;
        switch (n.kind) {
            case Node::Bool: n.value = v.Get<bool>(); break;
            case Node::Int: n.value = v.Get<int>(); break;
            case Node::Float: n.value = v.Get<double>(); break;
            default: n.value = v.Get<Rml::String>(); break;
        }
        hostOfNodes->typed(hostOfNodes->user, text(n.root->model), text(n.root->name), text(n.value.Get<Rml::String>()));
        return true;
    }
    int Size(void* p) override { return static_cast<int>(static_cast<Node*>(p)->items.size()); }
    Rml::DataVariable Child(void* p, const Rml::DataAddressEntry& a) override;
};
Definition scalar(Rml::DataVariableType::Scalar), list(Rml::DataVariableType::Array), group(Rml::DataVariableType::Struct);
Rml::DataVariable variable(Node& n) { return {n.kind == Node::List ? &list : n.kind == Node::Map ? &group : &scalar, &n}; }
Rml::DataVariable Definition::Child(void* p, const Rml::DataAddressEntry& a) {
    Node& n = *static_cast<Node*>(p);
    if (n.kind == Node::List) {
        if (a.index >= 0 && static_cast<size_t>(a.index) < n.items.size()) return variable(n.items[static_cast<size_t>(a.index)]);
        return a.name == "size" ? Rml::MakeLiteralIntVariable(static_cast<int>(n.items.size())) : Rml::DataVariable();
    }
    for (size_t i = 0; i < n.names.size(); i++) if (n.names[i] == a.name) return variable(n.items[i]);
    return {};
}

// As Value::write of value.rs. False when the bytes end early.
struct Reader {
    const uint8_t* at;
    size_t left;
    template <class T> bool raw(T& v) {
        if (left < sizeof v) return false;
        std::memcpy(&v, at, sizeof v), at += sizeof v, left -= sizeof v;
        return true;
    }
    bool words(std::string& s) {
        uint32_t n = 0;
        if (!raw(n) || left < n) return false;
        s.assign(reinterpret_cast<const char*>(at), n), at += n, left -= n;
        return true;
    }
    bool node(Node& n, int deep = 0) {
        uint8_t kind = 0;
        if (deep > 16 || !raw(kind) || kind > Node::Map) return false;
        n.kind = static_cast<Node::Kind>(kind);
        uint8_t b = 0; int32_t i = 0; double f = 0; std::string s; uint32_t count = 0;
        switch (n.kind) {
            case Node::Bool: return raw(b) && (n.value = b != 0, true);
            case Node::Int: return raw(i) && (n.value = static_cast<int>(i), true);
            case Node::Float: return raw(f) && (n.value = f, true);
            case Node::Text: return words(s) && (n.value = std::move(s), true);
            default: break;
        }
        if (!raw(count) || count > left) return false;
        n.items.resize(count);
        if (n.kind == Node::Map) n.names.resize(count); else n.names.clear();
        for (uint32_t k = 0; k < count; k++) if ((n.kind == Node::Map && !words(n.names[k])) || !node(n.items[k], deep + 1)) return false;
        return true;
    }
};

struct Ui {
    explicit Ui(const QwHost& h) : host(h), render(host), files(host), system(host) {}
    QwHost host;
    qw::CharsetFont charset;
    Render render;
    Files files;
    System system;
    Rml::Context* context = nullptr;
    std::map<std::pair<std::string, std::string>, std::unique_ptr<Root>> values;
    std::map<uint32_t, Rml::ElementDocument*> pages;
    uint32_t last = 0;

    Rml::Element* find(uint32_t page, QwStr what) const {
        const auto it = pages.find(page);
        return it == pages.end() ? nullptr : what.len ? it->second->QuerySelector(str(what)) : it->second;
    }
};

}  // namespace

extern "C" {

void qwui_stop(Ui* ui) {
    Rml::Shutdown();
    hostOfNodes = nullptr;
    delete ui;
}

Ui* qwui_start(const QwHost* host, int32_t w, int32_t h) {
    auto* ui = new Ui(*host);
    hostOfNodes = &ui->host;
    Rml::SetRenderInterface(&ui->render);
    Rml::SetSystemInterface(&ui->system);
    Rml::SetFileInterface(&ui->files);
    Rml::SetFontEngineInterface(ui->charset.engine());
    if (Rml::Initialise()) ui->context = Rml::CreateContext("main", {w, h});
    if (ui->context) return ui;
    qwui_stop(ui);
    return nullptr;
}

// family empty: its own. weight 0: as the file says.
int32_t qwui_font(Ui*, QwStr path, QwStr family, int32_t weight, int32_t fallback) {
    if (!family.len) return Rml::LoadFontFace(str(path), fallback != 0, static_cast<Rml::Style::FontWeight>(weight));
    return Rml::LoadFontFace(str(path), str(family), Rml::Style::FontStyle::Normal, static_cast<Rml::Style::FontWeight>(weight), fallback != 0);
}

// The letters of Quake, 16 x 16 of them: for the family "Quake", or for a new one whose number comes back.
int32_t qwui_charset(Ui* ui, const uint8_t* rgba, uint32_t w, uint32_t h, int32_t menu) {
    qw::Picture p{w, h, std::vector<uint8_t>(rgba, rgba + size_t{w} * h * 4)};
    if (menu) return ui->charset.setMenu(std::move(p)), 0;
    return std::atoi(ui->charset.set(std::move(p)).c_str() + 7);  // charsetN
}

void qwui_resize(Ui* ui, int32_t w, int32_t h, float ratio) {
    ui->context->SetDimensions({w, h});
    ui->context->SetDensityIndependentPixelRatio(ratio);
}

void qwui_clock(Ui* ui, double seconds) { ui->system.fixed = seconds; }

void qwui_render(Ui* ui, QwDrawing* out) {
    Render& r = ui->render;
    ui->context->Update();
    r.vertices.clear(), r.indices.clear(), r.draws.clear();
    ui->context->Render();
    *out = {r.vertices.data(), r.vertices.size(), r.indices.data(), r.indices.size(), r.draws.data(), r.draws.size()};
}

int32_t qwui_model(Ui* ui, QwStr name, const QwStr* events, size_t count) {
    const std::string model = str(name);
    Rml::DataModelConstructor c = ui->context->CreateDataModel(model);
    if (!c) return 0;
    for (size_t i = 0; i < count; i++) {
        const std::string event = str(events[i]);
        c.BindEventCallback(event, [ui, model, event](Rml::DataModelHandle, Rml::Event& ev, const Rml::VariantList& list) {
            std::vector<std::string> words;
            for (const Rml::Variant& v : list) words.push_back(v.Get<Rml::String>());
            std::vector<QwStr> args;
            for (const std::string& w : words) args.push_back(text(w));
            const std::string type = ev.GetType(), tag = ev.GetTargetElement() ? ev.GetTargetElement()->GetTagName() : "";
            ui->host.event(ui->host.user, text(model), text(event), text(type), text(tag), args.data(), args.size());
        });
    }
    return 1;
}

// A value of a model; the first time gives it its place, which must come before the pages that name it.
int32_t qwui_set(Ui* ui, QwStr model, QwStr name, const uint8_t* bytes, size_t len) {
    Node n;
    Reader r{bytes, len};
    if (!r.node(n) || r.left) return 0;
    Rml::DataModelConstructor c = ui->context->GetDataModel(str(model));
    if (!c) return 0;
    auto& root = ui->values[{str(model), str(name)}];
    if (root) {
        if (root->node.kind != n.kind) return 0;
        n.root = root.get();
        root->node = std::move(n);
        c.GetModelHandle().DirtyVariable(root->name);
        return 1;
    }
    root = std::make_unique<Root>(Root{str(model), str(name), std::move(n)});
    root->node.root = root.get();
    return c.BindCustomDataVariable(root->name, variable(root->node));
}

uint32_t qwui_open(Ui* ui, QwStr path) {
    Rml::ElementDocument* d = ui->context->LoadDocument(str(path));
    if (!d) return 0;
    ui->pages[++ui->last] = d;
    return ui->last;
}
void qwui_close(Ui* ui, uint32_t page) {
    const auto it = ui->pages.find(page);
    if (it == ui->pages.end()) return;
    it->second->Close();
    ui->pages.erase(it);
}
void qwui_show(Ui* ui, uint32_t page, int32_t on) {
    const auto it = ui->pages.find(page);
    if (it == ui->pages.end()) return;
    if (on) it->second->Show(Rml::ModalFlag::None, Rml::FocusFlag::None); else it->second->Hide();
}

int32_t qwui_class(Ui* ui, uint32_t page, QwStr what, QwStr name, int32_t on) {
    Rml::Element* e = ui->find(page, what);
    if (e) e->SetClass(str(name), on != 0);
    return e != nullptr;
}
int32_t qwui_style(Ui* ui, uint32_t page, QwStr what, QwStr name, QwStr value) {
    Rml::Element* e = ui->find(page, what);
    return e && e->SetProperty(str(name), str(value));
}
int32_t qwui_inner(Ui* ui, uint32_t page, QwStr what, QwStr rml) {
    Rml::Element* e = ui->find(page, what);
    if (e) e->SetInnerRML(str(rml));
    return e != nullptr;
}
int32_t qwui_inner_of(Ui* ui, uint32_t page, QwStr what, QwGive out, void* to) {
    Rml::Element* e = ui->find(page, what);
    if (!e) return 0;
    const std::string s = e->GetInnerRML();
    out(to, s.data(), s.size());
    return 1;
}
int32_t qwui_scroll(Ui* ui, uint32_t page, QwStr what, float top) {
    Rml::Element* e = ui->find(page, what);
    if (e) e->SetScrollTop(top);
    return e != nullptr;
}
int32_t qwui_reveal(Ui* ui, uint32_t page, QwStr what) {
    Rml::Element* e = ui->find(page, what);
    if (e) e->ScrollIntoView(Rml::ScrollIntoViewOptions(Rml::ScrollAlignment::Nearest));
    return e != nullptr;
}
// The words of the rows below `what` stand in columns of this many dp; one too long for its own takes two.
int32_t qwui_fit(Ui* ui, uint32_t page, QwStr what, float column) {
    Rml::Element* e = ui->find(page, what);
    if (!e) return 0;
    ui->context->Update();
    column *= ui->context->GetDensityIndependentPixelRatio();
    Rml::ElementList words;
    e->GetElementsByTagName(words, "sw");
    for (Rml::Element* w : words) {
        Rml::Element* chip = w->GetFirstChild();
        if (chip && chip->GetTagName() == "chip") w->SetClass("two", chip->GetScrollWidth() > column - 8 + 0.5f || w->GetOffsetWidth() > column + 0.5f);
    }
    return 1;
}
int32_t qwui_box(Ui* ui, uint32_t page, QwStr what, QwBox* out) {
    Rml::Element* e = ui->find(page, what);
    if (!e || !e->IsVisible(true)) return 0;
    const Rml::Vector2f at = e->GetAbsoluteOffset(Rml::BoxArea::Border), size = e->GetBox().GetSize(Rml::BoxArea::Border);
    *out = {at.x, at.y, size.x, size.y, e->GetScrollTop(), e->GetScrollHeight(), e->GetClientHeight()};
    return 1;
}

void qwui_mouse(Ui* ui, int32_t x, int32_t y) { ui->context->ProcessMouseMove(x, y, 0); }
void qwui_button(Ui* ui, int32_t down) {
    if (down) ui->context->ProcessMouseButtonDown(0, 0); else ui->context->ProcessMouseButtonUp(0, 0);
}
void qwui_wheel(Ui* ui, float by) { ui->context->ProcessMouseWheel(-by, 0); }

// The nearest thing under the mouse, going out from it, with this attribute; its value goes to `out`.
int32_t qwui_under(Ui* ui, QwStr attribute, QwGive out, void* to) {
    const std::string name = str(attribute);
    for (Rml::Element* e = ui->context->GetHoverElement(); e; e = e->GetParentNode())
        if (e->HasAttribute(name)) {
            const std::string v = e->GetAttribute<Rml::String>(name, "");
            out(to, v.data(), v.size());
            return 1;
        }
    return 0;
}

}  // extern "C"

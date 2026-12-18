#include "ui/screens.h"

#include <RmlUi/Core.h>

#include "ui/rml.h"

namespace qw {

struct Screens::Impl {
    std::unique_ptr<RmlUi> ui;
    Rml::ElementDocument* menuDoc = nullptr;
    Rml::ElementDocument* hudDoc = nullptr;
    Rml::DataModelHandle menuModel, hudModel;
    // Bound copies: RmlUi reads these; frame() copies the client state in and marks what changed.
    std::string input, status, state, source, map, clock, player;
    std::string page = "home", session;  // menu page (set by the document itself) and the top-bar session line
    bool canResume = false;
    Menu::Action pending = Menu::Action::None;
};

namespace {
template <class T>
void sync(Rml::DataModelHandle& m, const char* name, T& bound, const T& value) {
    if (bound == value) return;
    bound = value;
    m.DirtyVariable(name);
}
const char* actionId(Menu::Action a) {
    switch (a) {
        case Menu::Action::Open: return "open";
        case Menu::Action::Resume: return "resume";
        case Menu::Action::Quit: return "quit";
        default: return "";
    }
}
}  // namespace

std::unique_ptr<Screens> Screens::create(Renderer& r, const std::string& uiDir, const std::string& font, int width, int height,
                                         std::string& err) {
    std::unique_ptr<Screens> s(new Screens);
    s->impl_ = std::make_unique<Impl>();
    Impl& m = *s->impl_;
    m.ui = RmlUi::create(r, font, width, height, err);
    if (!m.ui) return nullptr;
    Rml::Context& ctx = m.ui->context();

    Rml::DataModelConstructor mc = ctx.CreateDataModel("menu");
    mc.Bind("input", &m.input);
    mc.Bind("status", &m.status);
    mc.Bind("can_resume", &m.canResume);
    mc.Bind("page", &m.page);
    mc.Bind("session", &m.session);
    Impl* ip = &m;
    mc.BindEventCallback("action", [ip](Rml::DataModelHandle, Rml::Event&, const Rml::VariantList& args) {
        const Rml::String a = args.empty() ? "" : args[0].Get<Rml::String>();
        ip->pending = a == "open" ? Menu::Action::Open : a == "resume" ? Menu::Action::Resume : a == "quit" ? Menu::Action::Quit : Menu::Action::None;
    });
    m.menuModel = mc.GetModelHandle();

    Rml::DataModelConstructor hc = ctx.CreateDataModel("hud");
    for (auto [name, ptr] : {std::pair{"state", &m.state}, {"source", &m.source}, {"map", &m.map}, {"clock", &m.clock}, {"player", &m.player}})
        hc.Bind(name, ptr);
    m.hudModel = hc.GetModelHandle();

    m.menuDoc = ctx.LoadDocument(uiDir + "/rml/menu.rml");
    m.hudDoc = ctx.LoadDocument(uiDir + "/rml/hud.rml");
    if (!m.menuDoc || !m.hudDoc) {
        err = "cannot load the UI documents from " + uiDir + "/rml";
        return nullptr;
    }
    return s;
}

Screens::~Screens() = default;

void Screens::resize(int width, int height) { impl_->ui->resize(width, height); }

void Screens::frame(Menu& menu, const HudState* hud, Overlay& out) {
    Impl& m = *impl_;
    sync(m.menuModel, "input", m.input, menu.input);
    sync(m.menuModel, "status", m.status, menu.status);
    sync(m.menuModel, "can_resume", m.canResume, menu.canResume);
    const std::string session = hud ? hud->source + (hud->map.empty() ? "" : "  ·  " + hud->map) : "sem origem";
    sync(m.menuModel, "session", m.session, session);
    if (hud) {
        sync(m.hudModel, "state", m.state, hud->state);
        sync(m.hudModel, "source", m.source, hud->source);
        sync(m.hudModel, "map", m.map, hud->map);
        sync(m.hudModel, "clock", m.clock, hud->clock);
        sync(m.hudModel, "player", m.player, hud->player);
    }
    if (hud && !m.hudDoc->IsVisible()) m.hudDoc->Show(Rml::ModalFlag::None, Rml::FocusFlag::None);
    if (!hud && m.hudDoc->IsVisible()) m.hudDoc->Hide();
    if (menu.open && !m.menuDoc->IsVisible()) m.menuDoc->Show();
    if (!menu.open && m.menuDoc->IsVisible()) m.menuDoc->Hide();
    m.ui->render(out);
}

void Screens::hover(float x, float y) { impl_->ui->context().ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0); }

Menu::Action Screens::click(float x, float y) {
    Rml::Context& ctx = impl_->ui->context();
    impl_->pending = Menu::Action::None;
    ctx.ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0);
    ctx.ProcessMouseButtonDown(0, 0);
    ctx.ProcessMouseButtonUp(0, 0);
    return impl_->pending;
}

bool Screens::buttonCentre(Menu::Action a, float& x, float& y) {
    if (!impl_->menuDoc->IsVisible()) return false;
    Rml::Element* e = impl_->menuDoc->GetElementById(actionId(a));
    if (!e || !e->IsVisible(true)) return false;
    const Rml::Vector2f p = e->GetAbsoluteOffset(Rml::BoxArea::Border);
    const Rml::Vector2f sz = e->GetBox().GetSize(Rml::BoxArea::Border);
    x = p.x + sz.x / 2;
    y = p.y + sz.y / 2;
    return true;
}

}  // namespace qw

#include "ui/screens.h"

#include <RmlUi/Core.h>

#include <algorithm>
#include <cstdio>
#include <utility>

#include "ui/font.h"
#include "ui/rml.h"

namespace qw {

struct Card {
    std::string addr, name, map, mode, players, ping;
    bool live = false;
    bool operator==(const Card&) const = default;
};

struct Screens::Impl {
    std::vector<Card> cards;
    Rml::String filter = "all";  // servers page: all, 1on1, 2on2, 4on4, ffa, or "players" (someone playing); UI-only state
    std::vector<DemoFile> demos;
    std::string browse;  // line above the cards: counting or empty
    std::string chosen;
    std::unique_ptr<RmlUi> ui;
    Rml::ElementDocument* menuDoc = nullptr;
    std::string uiDir, theme = "classico";
    Rml::ElementDocument* hudDoc = nullptr;
    Rml::ElementDocument* conDoc = nullptr;
    Rml::DataModelHandle conModel;
    std::vector<std::string> conLines;
    std::string conInput;
    Rml::DataModelHandle menuModel, hudModel;
    // Bound copies: RmlUi reads these; frame() copies the client state in and marks what changed.
    std::string input, status, state, source, map, clock, player, fps;
    bool bar = false;  // a source is open: the status bar shows
    std::string page = "home", session;  // menu page (set by the document itself) and the top-bar session line
    bool canResume = false, fullscreen = false, showHud = true, vsync = true;
    int fov = 90, scale = 100;
    std::string teamColor = "off", enemyColor = "off";
    std::string name;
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
        case Menu::Action::Refresh: return "refresh";
        case Menu::Action::ToggleFullscreen: return "fullscreen";
        case Menu::Action::ToggleHud: return "hud";
        case Menu::Action::ToggleVsync: return "vsync";
        case Menu::Action::FovDown: return "fov-down";
        case Menu::Action::FovUp: return "fov-up";
        case Menu::Action::TeamColor: return "teamcolor";
        case Menu::Action::ScaleDown: return "scale-down";
        case Menu::Action::ScaleUp: return "scale-up";
        case Menu::Action::EnemyColor: return "enemycolor";
        default: return "";
    }
}
}  // namespace

std::unique_ptr<Screens> Screens::create(Renderer& r, const std::string& uiDir, const std::string& font, int width, int height,
                                         std::string& err) {
    std::unique_ptr<Screens> s(new Screens);
    s->impl_ = std::make_unique<Impl>();
    Impl& m = *s->impl_;
    // an explicit font wins; else the selected UI folder's DejaVu; else the system font (never the working directory)
    std::string mainFont = font.empty() ? defaultFontPath() : font;
    if (FILE* f = font.empty() ? std::fopen((uiDir + "/fonts/DejaVuSans.ttf").c_str(), "rb") : nullptr) {
        std::fclose(f);
        mainFont = uiDir + "/fonts/DejaVuSans.ttf";
    }
    m.ui = RmlUi::create(r, mainFont, width, height, err, uiDir + "/fonts");
    if (!m.ui) return nullptr;
    Rml::Context& ctx = m.ui->context();

    Rml::DataModelConstructor mc = ctx.CreateDataModel("menu");
    mc.Bind("input", &m.input);
    mc.Bind("status", &m.status);
    mc.Bind("can_resume", &m.canResume);
    mc.Bind("page", &m.page);
    mc.Bind("session", &m.session);
    mc.Bind("browse", &m.browse);
    mc.Bind("name", &m.name);
    mc.Bind("fullscreen", &m.fullscreen);
    mc.Bind("show_hud", &m.showHud);
    mc.Bind("vsync", &m.vsync);
    mc.Bind("fov", &m.fov);
    mc.Bind("teamcolor", &m.teamColor);
    mc.Bind("scale", &m.scale);
    mc.Bind("enemycolor", &m.enemyColor);
    if (auto c = mc.RegisterStruct<Card>()) {
        c.RegisterMember("addr", &Card::addr);
        c.RegisterMember("name", &Card::name);
        c.RegisterMember("map", &Card::map);
        c.RegisterMember("mode", &Card::mode);
        c.RegisterMember("players", &Card::players);
        c.RegisterMember("ping", &Card::ping);
        c.RegisterMember("live", &Card::live);
    }
    mc.RegisterArray<std::vector<Card>>();
    mc.Bind("servers", &m.cards);
    mc.Bind("filter", &m.filter);
    if (auto d = mc.RegisterStruct<DemoFile>()) {
        d.RegisterMember("path", &DemoFile::path);
        d.RegisterMember("name", &DemoFile::name);
        d.RegisterMember("info", &DemoFile::info);
    }
    mc.RegisterArray<std::vector<DemoFile>>();
    mc.Bind("demos", &m.demos);
    Impl* ip = &m;
    mc.BindEventCallback("action", [ip](Rml::DataModelHandle, Rml::Event&, const Rml::VariantList& args) {
        const Rml::String a = args.empty() ? "" : args[0].Get<Rml::String>();
        if (a == "filter") {  // a view choice, not a client action
            ip->filter = args.size() > 1 ? args[1].Get<Rml::String>() : "all";
            ip->menuModel.DirtyVariable("filter");
            return;
        }
        ip->pending = a == "open" ? Menu::Action::Open : a == "resume" ? Menu::Action::Resume : a == "quit" ? Menu::Action::Quit
                    : a == "refresh" ? Menu::Action::Refresh : a == "fullscreen" ? Menu::Action::ToggleFullscreen
                    : a == "hud" ? Menu::Action::ToggleHud : a == "vsync" ? Menu::Action::ToggleVsync : a == "fov-down" ? Menu::Action::FovDown : a == "fov-up" ? Menu::Action::FovUp : a == "teamcolor" ? Menu::Action::TeamColor : a == "scale-down" ? Menu::Action::ScaleDown : a == "scale-up" ? Menu::Action::ScaleUp : a == "enemycolor" ? Menu::Action::EnemyColor : a == "pick" ? Menu::Action::Open : Menu::Action::None;
        ip->chosen = a == "pick" && args.size() > 1 ? args[1].Get<Rml::String>() : "";
        if (a == "pick" && ip->chosen.empty()) ip->pending = Menu::Action::None;  // never fall back to the typed field
    });
    m.menuModel = mc.GetModelHandle();

    Rml::DataModelConstructor hc = ctx.CreateDataModel("hud");
    for (auto [name, ptr] : {std::pair{"state", &m.state}, {"source", &m.source}, {"map", &m.map}, {"clock", &m.clock}, {"player", &m.player}, {"fps", &m.fps}})
        hc.Bind(name, ptr);
    hc.Bind("bar", &m.bar);
    m.hudModel = hc.GetModelHandle();

    Rml::DataModelConstructor cc = ctx.CreateDataModel("console");
    cc.RegisterArray<std::vector<std::string>>();
    cc.Bind("lines", &m.conLines);
    cc.Bind("input", &m.conInput);
    m.conModel = cc.GetModelHandle();

    ctx.SetDefaultScrollBehavior(Rml::ScrollBehavior::Instant, 1.f);  // the console's at-bottom check sees the whole step
    m.uiDir = uiDir;
    m.menuDoc = ctx.LoadDocument(uiDir + "/rml/menu.rml");
    m.conDoc = ctx.LoadDocument(uiDir + "/rml/console.rml");
    m.hudDoc = ctx.LoadDocument(uiDir + "/rml/hud.rml");
    if (!m.menuDoc || !m.hudDoc || !m.conDoc) {
        err = "cannot load the UI documents from " + uiDir + "/rml";
        return nullptr;
    }
    return s;
}

Screens::~Screens() = default;

bool Screens::setTheme(const std::string& name) {
    Impl& m = *impl_;
    if (name == m.theme) return true;
    const std::string path = name == "classico" ? m.uiDir + "/rml/menu.rml" : m.uiDir + "/themes/" + name + "/menu.rml";
    if (FILE* f = std::fopen(path.c_str(), "rb")) std::fclose(f);
    else return false;  // RmlUi would log an error; a missing theme just keeps the current one
    Rml::ElementDocument* doc = m.ui->context().LoadDocument(path);
    if (!doc) return false;
    if (m.menuDoc->IsVisible()) doc->Show();
    m.menuDoc->Close();
    m.menuDoc = doc;
    m.theme = name;
    return true;
}

void Screens::resize(int width, int height) {
    Rml::Element* log = impl_->conDoc->GetElementById("log");
    const bool atBottom = log && log->GetScrollTop() + log->GetClientHeight() >= log->GetScrollHeight() - 2;
    impl_->ui->resize(width, height);
    if (log && atBottom && impl_->conDoc->IsVisible()) {  // a console at the bottom stays there across the relayout
        impl_->ui->context().Update();
        log->SetScrollTop(log->GetScrollHeight());
    }
}

void Screens::frame(Menu& menu, const HudState* hud, const std::vector<ServerInfo>& servers, bool browsing, const Settings& settings, const Console& console,
                    Overlay& out) {
    Impl& m = *impl_;
    sync(m.menuModel, "name", m.name, settings.name);
    sync(m.menuModel, "fullscreen", m.fullscreen, settings.fullscreen);
    sync(m.menuModel, "show_hud", m.showHud, settings.showHud);
    sync(m.menuModel, "vsync", m.vsync, settings.vsync);
    sync(m.menuModel, "fov", m.fov, settings.fov);
    sync(m.menuModel, "scale", m.scale, settings.renderScale);
    sync(m.menuModel, "teamcolor", m.teamColor, Settings::colorsText(settings.teamColor));
    sync(m.menuModel, "enemycolor", m.enemyColor, Settings::colorsText(settings.enemyColor));
    if (m.page == "servers") {
        std::vector<const ServerInfo*> up;
        for (const ServerInfo& s : servers)
            if (s.pingMs >= 0) up.push_back(&s);
        size_t answered = up.size();
        std::erase_if(up, [&](const ServerInfo* s) {
            return m.filter == "players" ? s->players == 0 : m.filter != "all" && s->mode != m.filter;
        });
        std::stable_sort(up.begin(), up.end(), [](const ServerInfo* a, const ServerInfo* b) {
            return a->players != b->players ? a->players > b->players : a->pingMs < b->pingMs;
        });
        std::vector<Card> cards;
        for (const ServerInfo* s : up) {
            if (cards.size() >= 60) break;  // ponytail: no scrolling list yet, the 60 fullest servers
            const std::string addr = s->addr.str();
            cards.push_back({addr, s->name.empty() ? addr : s->name, s->map, s->mode,
                             std::to_string(s->players) + "/" + std::to_string(s->maxPlayers), std::to_string(s->pingMs) + " ms",
                             s->matchStatus.find("left") != std::string::npos || s->matchStatus.find("Countdown") != std::string::npos});
        }
        if (cards != m.cards) {
            m.cards = std::move(cards);
            m.menuModel.DirtyVariable("servers");
        }
        const std::string browse = browsing ? "Consultando servidores... " + std::to_string(answered) + " de " + std::to_string(servers.size())
                                   : servers.empty() ? "Nenhum servidor: verifique a rede e clique em Atualizar."
                                                     : std::to_string(answered) + " servidores responderam"
                                                           + (m.filter == "all" ? "." : ", " + std::to_string(up.size()) + " no filtro.");
        sync(m.menuModel, "browse", m.browse, browse);
    }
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
    sync(m.hudModel, "bar", m.bar, hud != nullptr && settings.showHud);
    const bool hudOn = true;  // the FPS counter is always there; the bar follows "bar"
    if (hudOn && !m.hudDoc->IsVisible()) m.hudDoc->Show(Rml::ModalFlag::None, Rml::FocusFlag::None);
    if (!hudOn && m.hudDoc->IsVisible()) m.hudDoc->Hide();
    if (menu.open && !m.menuDoc->IsVisible()) m.menuDoc->Show();
    if (!menu.open && m.menuDoc->IsVisible()) m.menuDoc->Hide();
    Rml::Element* log = m.conDoc->GetElementById("log");
    if (console.open) m.ui->context().Update();  // queued wheel scrolling lands before the at-bottom check
    const bool opening = console.open && !m.conDoc->IsVisible();
    const bool atBottom = log && log->GetScrollTop() + log->GetClientHeight() >= log->GetScrollHeight() - 2;
    bool newLines = false;
    if (console.open) {
        sync(m.conModel, "input", m.conInput, console.input);
        // ponytail: the last 40 lines are shown, no scrollback paging yet
        const auto& all = console.lines();
        std::vector<std::string> tail(all.size() > 40 ? all.end() - 40 : all.begin(), all.end());
        newLines = tail != m.conLines;
        sync(m.conModel, "lines", m.conLines, tail);
    }
    if (console.open && !m.conDoc->IsVisible()) m.conDoc->Show(Rml::ModalFlag::None, Rml::FocusFlag::None);
    if (console.open) m.conDoc->PullToFront();  // over the menu, which Show() may have raised this frame
    // Follow the newest line when the console opens, or when output arrives while already at the bottom; otherwise
    // leave the user's scroll alone. The model and layout update first, so the height includes the new lines.
    if (log && (opening || (newLines && atBottom))) {
        m.ui->context().Update();
        log->SetScrollTop(log->GetScrollHeight());
    }
    if (!console.open && m.conDoc->IsVisible()) m.conDoc->Hide();
    m.ui->render(out);
}

void Screens::showConsole(const Console& console) {
    Impl& m = *impl_;
    Rml::ElementDocument* d = m.conDoc;
    if (!console.open) {
        if (d->IsVisible()) d->Hide();
        m.ui->context().Update();
        return;
    }
    // opening: current lines, layout, then the newest line, all before the rest of this event batch is routed
    const auto& all = console.lines();
    std::vector<std::string> tail(all.size() > 40 ? all.end() - 40 : all.begin(), all.end());
    sync(m.conModel, "lines", m.conLines, tail);
    sync(m.conModel, "input", m.conInput, console.input);
    if (!d->IsVisible()) d->Show(Rml::ModalFlag::None, Rml::FocusFlag::None);
    d->PullToFront();
    m.ui->context().Update();
    if (Rml::Element* log = d->GetElementById("log")) log->SetScrollTop(log->GetScrollHeight());
}

bool Screens::consoleShown() const {
    // equal z-index: the context draws documents in order, so the console must come after the menu
    Rml::Context& ctx = impl_->ui->context();
    int con = -1, menu = -1;
    for (int i = 0; i < ctx.GetNumDocuments(); ++i) {
        if (ctx.GetDocument(i) == impl_->conDoc) con = i;
        if (ctx.GetDocument(i) == impl_->menuDoc) menu = i;
    }
    return impl_->conDoc->IsVisible() && (!impl_->menuDoc->IsVisible() || con > menu);
}

void Screens::setFps(const std::string& text) { sync(impl_->hudModel, "fps", impl_->fps, text); }

const std::string& Screens::page() const { return impl_->page; }

void Screens::setPage(const std::string& page) { sync(impl_->menuModel, "page", impl_->page, page); }

void Screens::setDemos(std::vector<DemoFile> demos) {
    if (demos == impl_->demos) return;
    impl_->demos = std::move(demos);
    impl_->menuModel.DirtyVariable("demos");
}

std::string Screens::takeChosen() { return std::exchange(impl_->chosen, {}); }

void Screens::hover(float x, float y) { impl_->ui->context().ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0); }

void Screens::button(float x, float y, bool down) {
    Rml::Context& ctx = impl_->ui->context();
    ctx.ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0);
    if (down) ctx.ProcessMouseButtonDown(0, 0);
    else ctx.ProcessMouseButtonUp(0, 0);
}

void Screens::wheel(float dy) { impl_->ui->context().ProcessMouseWheel(-dy, 0); }

Menu::Action Screens::click(float x, float y) {
    Rml::Context& ctx = impl_->ui->context();
    impl_->pending = Menu::Action::None;
    impl_->chosen.clear();
    ctx.ProcessMouseMove(static_cast<int>(x), static_cast<int>(y), 0);
    ctx.ProcessMouseButtonDown(0, 0);
    ctx.ProcessMouseButtonUp(0, 0);
    return impl_->pending;
}

namespace {
bool centre(Rml::Element* e, float& x, float& y) {
    if (!e || !e->IsVisible(true)) return false;
    const Rml::Vector2f p = e->GetAbsoluteOffset(Rml::BoxArea::Border);
    const Rml::Vector2f sz = e->GetBox().GetSize(Rml::BoxArea::Border);
    x = p.x + sz.x / 2;
    y = p.y + sz.y / 2;
    return true;
}
}  // namespace

bool Screens::buttonCentre(Menu::Action a, float& x, float& y) {
    return impl_->menuDoc->IsVisible() && centre(impl_->menuDoc->GetElementById(actionId(a)), x, y);
}

bool Screens::firstCentre(const char* tag, float& x, float& y) {
    return impl_->menuDoc->IsVisible() && centre(impl_->menuDoc->QuerySelector(tag), x, y);
}

}  // namespace qw

//! Shared menu, viewer, HUD, editor and console documents.
use crate::{Drawn, Event, Host, Page, Ui, Value, default_fonts};
macro_rules! row {
    ($($k:literal => $v:expr),* $(,)?) => {Value::Map(vec![$(($k, Value::from($v))),*])}
}
mod browser;
mod choices;
mod hud;
mod options;
mod rows;
mod watch;
pub use browser::Demo;
pub use hud::{Hud, Score};
use qwcore::client::settings::Settings;
use qwcore::ui::{
    tint::{MENU_BLUE, dyed_page},
    words::Words,
};
use qwcore::world::Picture;
pub use rows::{Display, Kit, Maker, Mode, Opt, Swatch, cross_name};
use std::{borrow::Cow, cell::RefCell, rc::Rc};
pub use watch::{Player, Watch};

/// Commands go to the in-game command interpreter. Only a provider button requests external sign-in.
#[derive(Debug, PartialEq)]
pub enum Request {
    Command(String),
    SignIn(&'static str),
    Open(String),
    Button(String),
    Changed(String, Value),
}
pub trait Client {
    fn request(&mut self, request: Request);
}

#[derive(Default)]
struct Look {
    words: Words,
    color: u32,
    letters: i32,
}
struct Files(Box<dyn Host>, Rc<RefCell<Look>>, String);
impl Host for Files {
    fn file(&mut self, path: &str) -> Option<Vec<u8>> {
        let bytes = match path.strip_prefix("ui/") {
            Some(relative) => self.0.file(&format!("{}/{relative}", self.2))?,
            None => self.0.file(path)?,
        };
        let look = self.1.borrow();
        if (look.color != MENU_BLUE || look.letters != 100)
            && (path.ends_with(".rcss") || path.ends_with(".rml"))
            && let Some(text) = dyed_page(
                path,
                std::str::from_utf8(&bytes).ok()?,
                look.color,
                look.letters,
            )
        {
            return Some(text.into_bytes());
        }
        Some(bytes)
    }
    fn picture(&mut self, name: &str) -> Option<Picture> {
        match name.strip_prefix("ui/") {
            Some(relative) => self.0.picture(&format!("{}/{relative}", self.2)),
            None => self.0.picture(name),
        }
    }
    fn translate<'a>(&'a mut self, text: &'a str) -> Option<Cow<'a, str>> {
        self.1
            .borrow()
            .words
            .shown(text)
            .map(|s| Cow::Owned(s.into_owned()))
    }
    fn log(&mut self, serious: bool, text: &str) {
        self.0.log(serious, text)
    }
}

fn group(text: &'static str, flags: &'static str, lists: &'static str) -> Value {
    Value::Map(
        text.split_whitespace()
            .map(|k| (k, "".into()))
            .chain(flags.split_whitespace().map(|k| (k, false.into())))
            .chain(lists.split_whitespace().map(|k| (k, Value::List(vec![]))))
            .collect(),
    )
}

fn bind(ui: &mut Ui) -> bool {
    let card = browser::empty_card();
    let frags = group("frags top bottom name", "", "");
    let mut watch = group(
        "title time length speed split",
        "on live demo auto_on free paused can_split director hud map3d",
        "",
    );
    if let Value::Map(fields) = &mut watch {
        fields.extend([
            ("views", 1.into()),
            ("heat", (-1).into()),
            ("xray", (-1).into()),
        ]);
    }
    let mut edit = group(
        "name size back round clear look",
        "undo redo starts busy",
        "",
    );
    if let Value::Map(fields) = &mut edit {
        fields.extend([
            ("left", true.into()),
            ("x", "0px".into()),
            ("y", "0px".into()),
        ]);
    }
    for (model, events, groups) in [
        (
            "menu",
            &["action"][..],
            vec![
                (
                    "input status version_here version_there version_state upd_state upd_version upd_text art_state art_size browse name query watchers view jump_query lg_busy lg_who lg_pass lg_me lg_rating lg_home lg_cap lg_clock lg_what lg_left lg_season lg_mode lg_region lg_state lg_join lg_note map_first me my_team cfg_query cfg_now cfg_naming cfg_name demo_query event_kind he_about",
                    "".into(),
                ),
                ("page", "home".into()),
                ("sort", "players".into()),
                ("map_set", "played".into()),
                ("filter", "all".into()),
                ("stab", "cfgs".into()),
                ("teamcolor enemycolor", "off".into()),
                ("quit_text", "Quit".into()),
                ("lg_step", "out".into()),
                (
                    "can_resume local in_server watches test_offer share_ask art_visible unsaved fullscreen sort_up lg_quick lg_accepted lg_open logo_model no_opts demo_hub",
                    false.into(),
                ),
                (
                    "game_row show_hud vsync lg_tab my_player sparks",
                    true.into(),
                ),
                ("upd_percent art_percent lg_field maps_more", 0.into()),
                ("fov", 90.into()),
                ("scale", 100.into()),
                (
                    "people rules servers tiles crowd demos jumps jump_runs recent lg_modes lg_seats lg_pool lg_ladder lg_games lg_cups lg_queues maps configs moments events item_ticks hud_pieces he_pieces watch_players segments",
                    Value::List(vec![]),
                ),
                ("sel quick", card),
                (
                    "jump_now",
                    group(
                        "map name best runs pick play watch speeds last",
                        "missing sel",
                        "",
                    ),
                ),
                ("watch", watch),
                ("he", edit),
            ],
        ),
        (
            "hud",
            &[],
            vec![
                (
                    "state map clock player fps cross rtc rtc_place score_title score_info score_left score_margin score_fade spectators spectator_label speed bc_mapimage bc_heat bc_off bc_time bc_map bc_pov bc_gun match_time match_note match_watching neo ammo_kind took_name took_items took_lives health_icon armor_icon ammo_icon armor_class",
                    "".into(),
                ),
                ("health_fill armor_fill ammo_fill", "0%".into()),
                ("crosscolor", "#ffffffd0".into()),
                ("crosssize", "22dp".into()),
                ("score_fill", "#0a0d13f0".into()),
                ("score_move", "none".into()),
                ("kills_side", "right".into()),
                ("kills_size", "15dp".into()),
                ("kills_gap", "0.2em".into()),
                ("kills_iw", "2.93em".into()),
                ("kills_ih", "1.33em".into()),
                ("team_side", "left".into()),
                (
                    "bar scores grouped dense stats bc_on bc_ending match match_ending free_camera art flat swapped",
                    false.into(),
                ),
                ("score_head score_border", true.into()),
                ("health", (-1).into()),
                (
                    "armor ammo items active shells nails rockets cells",
                    0.into(),
                ),
                (
                    "notify center labels rows weapons powers pieces kills best team bc_views bc_marks bc_hold bc_teams bc_powers",
                    Value::List(vec![]),
                ),
                ("bc_a bc_b side_a side_b", frags),
            ],
        ),
        (
            "console",
            &[],
            vec![("lines", Value::List(vec![])), ("input after", "".into())],
        ),
    ] {
        if !ui.model(model, events) {
            return false;
        }
        for (names, value) in groups {
            for name in names.split_whitespace() {
                if !ui.set(model, name, value.clone()) {
                    return false;
                }
            }
        }
    }
    true
}

const DOCS: [&str; 5] = ["menu", "hud", "console", "viewer", "hudedit"];
pub struct Screens {
    pub ui: Ui,
    root: String,
    look: Rc<RefCell<Look>>,
    pages: Vec<(Page, bool)>,
    theme: String,
    doomed: String,
    pub selected: String,
    pub maps_shown: usize,
    /// What the settings can offer.
    pub kit: Kit,
    options: options::Options,
    held: i32,
    since: [f64; 7],
    demos: Vec<Demo>,
    demo_sel: String,
    addresses: Vec<String>,
    current: String,
}

impl Screens {
    pub fn new(host: Box<dyn Host>, root: &str, w: u32, h: u32) -> Result<Self, &'static str> {
        let look = Rc::new(RefCell::new(Look {
            color: MENU_BLUE,
            letters: 100,
            ..Look::default()
        }));
        let mut ui = Ui::new(Box::new(Files(host, look.clone(), root.into())), w, h)
            .ok_or("RmlUi unavailable")?;
        if !default_fonts(&mut ui, &format!("{root}/fonts")) || !bind(&mut ui) {
            return Err("cannot initialize page models or fonts");
        }
        if let Ok(files) = std::fs::read_dir(format!("{root}/fonts/text")) {
            let mut paths: Vec<_> = files.flatten().map(|f| f.path()).collect();
            paths.sort();
            for path in paths {
                if matches!(
                    path.extension().and_then(|s| s.to_str()),
                    Some("ttf" | "otf")
                ) && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
                {
                    let family = stem.split_once('-').map_or(stem, |(family, _)| family);
                    ui.font(
                        &path.to_string_lossy(),
                        family,
                        if stem.contains("Bold") { 700 } else { 400 },
                        false,
                    );
                }
            }
        }
        let mut s = Self {
            ui,
            root: root.into(),
            look,
            pages: vec![],
            theme: String::new(),
            doomed: String::new(),
            selected: String::new(),
            maps_shown: 48,
            kit: Kit::default(),
            options: options::Options::default(),
            held: -1,
            since: [0.; 7],
            demos: vec![],
            demo_sel: String::new(),
            addresses: vec![],
            current: String::new(),
        };
        s.appearance("classico", "en", "", 100)?;
        Ok(s)
    }
    pub fn appearance(
        &mut self,
        theme: &str,
        language: &str,
        color: &str,
        letters: i32,
    ) -> Result<(), &'static str> {
        if !matches!(
            theme,
            "classico" | "cinematica" | "esports" | "industrial" | "qwleague"
        ) {
            return Err("unknown theme");
        }
        let words = match language {
            "en" => Words::default(),
            "pt-BR" => {
                let data = self
                    .ui
                    .host()
                    .file(&format!("{}/lang/pt-BR.txt", self.root))
                    .ok_or("missing translation")?;
                Words::parse(std::str::from_utf8(&data).map_err(|_| "invalid translation")?)
            }
            _ => return Err("unknown language"),
        };
        let color = Settings::parse_rgb(color)
            .and_then(|v| u32::try_from(v).ok())
            .unwrap_or(MENU_BLUE);
        let old = self.look.replace(Look {
            words,
            color,
            letters: letters.clamp(80, 120),
        });
        let mut next = Vec::new();
        for (i, name) in DOCS.iter().enumerate() {
            let folder = if i == 0 && theme != "classico" {
                format!("themes/{theme}")
            } else {
                "rml".into()
            };
            let Some(page) = self.ui.open(&format!("{}/{folder}/{name}.rml", self.root)) else {
                for (p, _) in next {
                    self.ui.close(p)
                }
                self.look.replace(old);
                return Err("cannot load document");
            };
            self.ui.class(page, "", "league", theme == "qwleague");
            self.ui.class(page, "", "plain", true);
            self.ui.style(page, "", "font-family", "DejaVu Sans");
            let visible = self.pages.get(i).is_some_and(|p| p.1);
            self.ui.show(page, visible);
            next.push((page, visible));
        }
        for (page, _) in self.pages.drain(..) {
            self.ui.close(page)
        }
        self.pages = next;
        self.options = options::Options::default();
        self.theme = theme.into();
        Ok(())
    }
    pub fn show(&mut self, name: &str, on: bool) -> Option<Page> {
        let (p, visible) = self.pages.get_mut(DOCS.iter().position(|&n| n == name)?)?;
        self.ui.show(*p, on);
        *visible = on;
        Some(*p)
    }
    pub fn render(
        &mut self,
        drawn: &mut Drawn,
        client: &mut impl Client,
    ) -> Result<(), &'static str> {
        self.fit_options();
        self.ui.render(drawn);
        for event in self.ui.events() {
            self.dispatch(event, client)?
        }
        Ok(())
    }
    fn text(&mut self, name: &str) -> String {
        match self.ui.get("menu", name) {
            Some(Value::Text(t)) => t.clone(),
            _ => String::new(),
        }
    }
    fn typed(&mut self) -> &'static str {
        match self.text("page").as_str() {
            "jump" => "jump_query",
            "settings" if !self.text("cfg_naming").is_empty() => "cfg_name",
            "settings" => "cfg_query",
            "demos" => "demo_query",
            _ => "query",
        }
    }
    fn name_config(&mut self, name: &str) {
        self.doomed.clear();
        self.ui.set("menu", "cfg_naming", name);
        self.ui
            .set("menu", "cfg_name", if name == "+" { "" } else { name });
    }
    pub fn search(&mut self, add: &str) {
        let field = self.typed();
        let mut q = self.text(field);
        if q.len().saturating_add(add.len()) > 64 {
            return;
        }
        q.push_str(add);
        if field == "cfg_name" {
            q = q.to_ascii_lowercase().replace(' ', "-");
            q.retain(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'));
            q.truncate(32);
        }
        self.ui.set("menu", field, q);
        if field == "demo_query" {
            self.filter_demos()
        }
    }
    pub fn search_back(&mut self, all: bool) -> bool {
        let field = self.typed();
        if all && field == "cfg_name" {
            self.name_config("");
            return true;
        }
        let mut q = self.text(field);
        if q.is_empty() {
            return false;
        }
        if all {
            q.clear()
        } else {
            q.pop();
        }
        self.ui.set("menu", field, q);
        if field == "demo_query" {
            self.filter_demos()
        }
        true
    }
    pub fn dispatch(&mut self, event: Event, client: &mut impl Client) -> Result<(), &'static str> {
        let (kind, tag, args) = match event {
            Event::Changed { model, name } if model == "menu" => {
                let value = self.ui.get(&model, &name).ok_or("unknown field")?.clone();
                client.request(Request::Changed(name, value));
                return Ok(());
            }
            Event::Action {
                model,
                name,
                kind,
                tag,
                args,
            } if model == "menu" && name == "action" => (kind, tag, args),
            _ => return Err("unknown event"),
        };
        let a = args.first().ok_or("missing action")?.as_str();
        let v = args.get(1).map_or("", String::as_str);
        let mut command = String::new();
        match a {
            "option" => {
                if let Some(line) = self.options.pressed(&kind, &args)? {
                    client.request(Request::Command(line))
                }
            }
            "cmd" if kind == "dblclick" && tag == "button" => {}
            "cmd" => match v {
                "league_login google" => client.request(Request::SignIn("google")),
                "league_login discord" => client.request(Request::SignIn("discord")),
                _ => command = v.into(),
            },
            "events" => {
                self.ui.set("menu", "event_kind", v);
            }
            "configs" => {
                self.ui.set("menu", "page", "settings");
                self.ui.set("menu", "stab", "cfgs");
                self.ui.set("menu", "cfg_query", "");
            }
            "cfg-name" => self.name_config(v),
            "cfg-delete" => {
                if !v.is_empty() && self.doomed == v {
                    command = format!("cfg_delete {v}");
                    self.doomed.clear()
                } else {
                    self.doomed = v.into()
                }
                if let Some(Value::List(mut rows)) = self.ui.get("menu", "configs").cloned() {
                    for row in &mut rows {
                        if let Value::Map(fields) = row {
                            let asked = fields.iter().any(|(k, val)| {
                                *k == "name" && val == &Value::Text(self.doomed.clone())
                            });
                            if let Some((_, val)) = fields.iter_mut().find(|(k, _)| *k == "asked") {
                                *val = asked.into()
                            }
                        }
                    }
                    self.ui.set("menu", "configs", rows);
                }
            }
            "cfg-ok" => {
                let from = self.text("cfg_naming");
                let to = self.text("cfg_name");
                if !from.is_empty() && !to.is_empty() && from != to {
                    command = if from == "+" {
                        format!("cfg_new {to}")
                    } else {
                        format!("cfg_rename {from} {to}")
                    };
                }
            }
            "stab" => {
                self.options = options::Options::default();
                self.name_config("");
                self.ui.set("menu", "stab", v);
                self.ui.set("menu", "cfg_query", "");
            }
            "select" => self.selected = v.into(),
            "sort" => {
                let up = if self.text("sort") == v {
                    self.ui.get("menu", "sort_up") == Some(&Value::Bool(false))
                } else {
                    v != "players"
                };
                self.ui.set("menu", "sort", v);
                self.ui.set("menu", "sort_up", up);
                command = format!("set menu_serversort {v}{}", if up { '+' } else { '-' });
            }
            "clear-search" => {
                let field = self.typed();
                self.ui.set("menu", field, "");
                if field == "demo_query" {
                    self.filter_demos()
                }
            }
            "maps" => {
                if v == "more" {
                    self.maps_shown = self.maps_shown.saturating_add(48)
                } else {
                    self.maps_shown = 48;
                    self.ui.set("menu", "map_set", v);
                }
            }
            "filter" => {
                self.ui.set("menu", "filter", v);
                command = format!("set menu_serverfilter {v}");
            }
            "pick" if v.is_empty() => {}
            "pick" => client.request(Request::Open(v.into())),
            "open" => client.request(Request::Open(self.text("input"))),
            "resume" | "quit" | "refresh" | "fullscreen" | "hud" | "vsync" | "fov-down"
            | "fov-up" | "teamcolor" | "scale-down" | "scale-up" | "enemycolor" => {
                client.request(Request::Button(a.into()))
            }
            _ => return Err("unknown action"),
        }
        if !command.is_empty() {
            if command.contains(['\n', '\r', ';', '\0']) {
                return Err("invalid command");
            }
            client.request(Request::Command(command))
        }
        Ok(())
    }
}

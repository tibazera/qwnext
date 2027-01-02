#![allow(clippy::unwrap_used)]
use qwcore::{client::settings::Settings, net::browser::ServerInfo};
use qwui::{
    Drawn, Event, Host, Value,
    screens::{Client, Demo, Hud, Request, Score, Screens, Watch},
};
use std::{cell::RefCell, fs, path::Path, rc::Rc};
struct Fake(Vec<Request>);
impl Client for Fake {
    fn request(&mut self, r: Request) {
        self.0.push(r)
    }
}
struct Files(Rc<RefCell<Vec<String>>>);
impl Host for Files {
    fn log(&mut self, _: bool, text: &str) {
        if !text.starts_with("no picture") && !text.starts_with("Could not load texture") {
            self.0.borrow_mut().push(text.into());
        }
    }
}
fn action(a: &str, v: &str) -> Event {
    Event::Action {
        model: "menu".into(),
        name: "action".into(),
        kind: "click".into(),
        tag: "button".into(),
        args: vec![a.into(), v.into()],
    }
}
fn walk(path: &Path, s: &mut Screens, f: &mut Fake) {
    for file in fs::read_dir(path).unwrap() {
        let path = file.unwrap().path();
        if path.is_dir() {
            walk(&path, s, f);
            continue;
        }
        if !path.extension().is_some_and(|e| e == "rml") {
            continue;
        }
        let source = fs::read_to_string(&path).unwrap();
        for event in source.split("data-event-").skip(1) {
            let code = event.split('"').nth(1).unwrap();
            for line in code.split(';').map(str::trim) {
                if let Some(a) = line.strip_prefix("action('") {
                    let name = a.split('\'').next().unwrap();
                    assert!(s.dispatch(action(name, ""), f).is_ok(), "{path:?}: {line}");
                } else {
                    let (field, _) = line.split_once(" = ").unwrap();
                    assert!(s.ui.get("menu", field).is_some(), "{path:?}: {line}");
                }
            }
        }
    }
}
#[test]
fn screens() {
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../ui");
    let log = Rc::new(RefCell::new(Vec::new()));
    let mut s = Screens::new(Box::new(Files(log.clone())), root, 1920, 1080).unwrap();
    let mut f = Fake(vec![]);
    let mut out = Drawn::default();
    let mut settings = Settings::default();
    let menu = s.show("menu", true).unwrap();
    s.render(&mut out, &mut f).unwrap();
    let b = s.ui.place(menu, "nav tab.play").unwrap();
    s.ui.mouse((b.x + b.width / 2.) as i32, (b.y + b.height / 2.) as i32);
    s.ui.button(true);
    s.ui.button(false);
    s.render(&mut out, &mut f).unwrap();
    assert_eq!(s.ui.get("menu", "page"), Some(&"servers".into()));
    let servers = [("a", 76), ("b", 10)].map(|(name, ping_ms)| ServerInfo {
        named: name.into(),
        map: "dm6".into(),
        players: 1,
        max_players: 4,
        ping_ms,
        ..Default::default()
    });
    s.servers(&servers, &settings, false);
    assert_eq!(s.selected_server(), "b");
    s.move_server(1);
    s.servers(&servers, &settings, false);
    assert_eq!(s.selected_server(), "a");
    s.ui.set("menu", "page", "demos");
    s.set_demos(
        ["dm3", "dm6"]
            .map(|n| Demo {
                name: n.into(),
                path: format!("{n}.mvd"),
                ..Default::default()
            })
            .into(),
        false,
    );
    s.move_demo(1);
    assert_eq!(s.selected_demo(), Some("dm6.mvd"));
    s.search("3");
    assert_eq!(s.selected_demo(), Some("dm3.mvd"));
    s.search_back(true);
    s.watch(
        &Watch {
            demo: true,
            time: 1.,
            speed: 1.,
            length: 10.,
            ..Default::default()
        },
        None,
    )
    .unwrap();
    assert!(matches!(s.ui.get("menu","segments"),Some(Value::List(v)) if v.len()==40));
    s.ui.set("menu", "page", "settings");
    s.ui.set("menu", "stab", "video");
    s.render(&mut out, &mut f).unwrap();
    s.options(&settings).unwrap();
    s.move_option(1);
    assert!(s.option_line(1).is_some());
    s.render(&mut out, &mut f).unwrap();
    // A real click on a switch, and a bar that follows the mouse only from where the button went down.
    s.show("menu", true).unwrap();
    s.ui.set("menu", "stab", "som");
    s.options(&settings).unwrap();
    s.render(&mut out, &mut f).unwrap();
    f.0.clear();
    let page = s.show("menu", true).unwrap();
    let mut press = |s: &mut Screens, f: &mut Fake, what: &str, down: Option<bool>| {
        let at = s.ui.place(page, what).unwrap();
        s.ui.mouse(
            (at.x + at.width / 2.) as i32,
            (at.y + at.height / 2.) as i32,
        );
        match down {
            Some(true) => s.ui.button(true),
            Some(false) => s.release(),
            None => {}
        }
        s.render(&mut out, f).unwrap();
        std::mem::take(&mut f.0)
    };
    let volume = |v: &str| [Request::Command(format!("volume {v}"))];
    assert_eq!(press(&mut s, &mut f, "#opt-0 [n='5']", None), []);
    assert_eq!(
        press(&mut s, &mut f, "#opt-0 [n='6']", Some(true)),
        volume("0.3")
    );
    assert_eq!(
        press(&mut s, &mut f, "#opt-0 [n='9']", None),
        volume("0.45")
    );
    assert_eq!(press(&mut s, &mut f, "#opt-1 [n='9']", None), []);
    assert_eq!(press(&mut s, &mut f, "#opt-1 [n='9']", Some(false)), []);
    assert_eq!(press(&mut s, &mut f, "#opt-0 [n='3']", None), []);
    let h = Hud {
        health: 120,
        armor: 150,
        items: 32768 | 32,
        active: 32,
        scores: true,
        rows: vec![Score::default()],
        ..Default::default()
    };
    for style in ["original", "remaster", "league", "arena", "core", "edge"] {
        settings.hud_style = style.into();
        s.hud(&h, &settings, false, true);
        s.render(&mut out, &mut f).unwrap();
    }
    assert_eq!(s.ui.get("hud", "armor_fill"), Some(&"75%".into()));
    s.ui.set("menu", "stab", "cfgs");
    for theme in [
        "classico",
        "esports",
        "industrial",
        "cinematica",
        "qwleague",
    ] {
        for lang in ["en", "pt-BR"] {
            s.appearance(theme, lang, "#2288aa", 110).unwrap();
            for doc in ["menu", "hud", "viewer", "hudedit", "console"] {
                s.show(doc, true).unwrap();
            }
            for p in [
                "home", "league", "demos", "settings", "servers", "jump", "cast",
            ] {
                assert!(s.ui.set("menu", "page", p));
                s.render(&mut out, &mut f).unwrap();
                assert!(!out.overlay.draws.is_empty());
                out.changes.clear();
            }
        }
    }
    let cpp = include_str!("../../../../src/ui/screens.cpp");
    for (prefix, model) in [
        ("mc.Bind(\"", "menu"),
        ("hc.Bind(\"", "hud"),
        ("cc.Bind(\"", "console"),
    ] {
        for item in cpp.split(prefix).skip(1) {
            let field = item.split('"').next().unwrap();
            assert!(s.ui.get(model, field).is_some(), "{model}.{field}");
        }
    }
    walk(Path::new(root), &mut s, &mut f);
    assert!(
        log.borrow().is_empty(),
        "{:?}",
        log.borrow().iter().take(6).collect::<Vec<_>>()
    );
    f.0.clear();
    for (a, v) in [("configs", ""), ("cfg-name", "+")] {
        s.dispatch(action(a, v), &mut f).unwrap()
    }
    s.search("New Zn#");
    assert_eq!(s.ui.get("menu", "cfg_name"), Some(&Value::from("new-zn")));
    for (a, v) in [
        ("cfg-ok", ""),
        ("cfg-delete", "old"),
        ("cfg-delete", "old"),
        ("sort", "ping"),
        ("sort", "ping"),
        ("cmd", "league_login discord"),
        ("pick", ""),
    ] {
        s.dispatch(action(a, v), &mut f).unwrap();
    }
    assert_eq!(
        f.0,
        [
            Request::Command("cfg_new new-zn".into()),
            Request::Command("cfg_delete old".into()),
            Request::Command("set menu_serversort ping+".into()),
            Request::Command("set menu_serversort ping-".into()),
            Request::SignIn("discord")
        ]
    );
}

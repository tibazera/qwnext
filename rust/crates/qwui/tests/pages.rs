//! A page that lives: models, lists, clicks, typing, words, letters. No card is needed: what is drawn is a list of triangles.
#![allow(clippy::unwrap_used)]

use std::borrow::Cow;
use std::collections::HashMap;

use qwcore::ui::words::Words;
use qwcore::ui::{Overlay, PictureChange};
use qwcore::world::Picture;
use qwui::{Drawn, Event, Host, Ui, Value, default_fonts, escaped};

const PAGE: &str = r##"<rml><head><style>
body { font-family: "DejaVu Sans"; font-size: 20dp; width: 100%; height: 100%; color: #fff; }
div, button, input, p { display: block; }
#go { position: absolute; left: 10px; top: 10px; width: 100px; height: 40px; background-color: #0070f0; }
#list { position: absolute; left: 10px; top: 100px; width: 300px; height: 60px; overflow: auto; }
#list p { height: 30px; }
#turned { position: absolute; left: 400px; top: 10px; width: 50px; height: 50px; decorator: linear-gradient(90deg, #f00, #00f); }
#letters { position: absolute; left: 400px; top: 100px; font-family: charset1; }
.red { color: #f00; }
</style></head><body data-model="menu">
<button id="go" n="here" data-event-click="action('play', who.name, 7)">Play</button>
<div id="list"><p data-for="m : maps" data-class-red="m.hot">{{m.name}} {{m.size}}</p></div>
<span id="count">{{maps.size}}</span>
<input id="full" type="checkbox" data-checked="full" style="position: absolute; left: 10px; top: 300px; width: 20px; height: 20px;"/>
<div id="turned"></div><div id="letters">AB</div>
<img src="two.png" style="position: absolute; left: 500px; top: 10px;"/>
</body></rml>"##;

struct Pages(Words);

impl Host for Pages {
    fn file(&mut self, path: &str) -> Option<Vec<u8>> {
        if path.ends_with("page.rml") {
            return Some(PAGE.as_bytes().to_vec());
        }
        std::fs::read(path).ok()
    }
    fn picture(&mut self, name: &str) -> Option<Picture> {
        name.ends_with("two.png").then(|| Picture {
            w: 2,
            h: 1,
            rgba: vec![255, 255, 255, 128, 10, 20, 30, 255],
            packed: None,
        })
    }
    fn translate<'a>(&'a mut self, words: &'a str) -> Option<Cow<'a, str>> {
        self.0.shown(words)
    }
}

fn map(name: &str, size: i32, hot: bool) -> Value {
    Value::Map(vec![
        ("name", name.into()),
        ("size", size.into()),
        ("hot", hot.into()),
    ])
}

/// All that an overlay names is there.
fn sound(o: &Overlay, known: &HashMap<u32, Picture>) {
    for d in &o.draws {
        let part = &o.indices[d.first as usize..(d.first + d.count) as usize];
        assert!(part.iter().all(|&i| (i as usize) < o.vertices.len()));
        assert!(d.picture == 0 || known.contains_key(&d.picture));
    }
}

fn take(drawn: &mut Drawn, known: &mut HashMap<u32, Picture>) {
    for change in drawn.changes.drain(..) {
        match change {
            PictureChange::New { id, picture, .. } => assert!(known.insert(id, picture).is_none()),
            PictureChange::Gone(id) => assert!(known.remove(&id).is_some()),
        }
    }
}

#[test]
fn a_page_lives() {
    let words = Words([("Play".to_owned(), "Jogar".to_owned())].into());
    let mut ui = Ui::new(Box::new(Pages(words)), 1440, 1080).unwrap();
    assert!(
        Ui::new(Box::new(Pages(Words::default())), 9, 9).is_none(),
        "one at a time"
    );
    let fonts = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../ui/fonts");
    assert!(default_fonts(&mut ui, fonts));
    let letters = Picture {
        w: 128,
        h: 128,
        rgba: vec![255; 128 * 128 * 4],
        packed: None,
    };
    assert_eq!(ui.charset(&letters).as_deref(), Some("charset1"));
    assert!(ui.charset(&Picture::default()).is_none());

    assert!(ui.model("menu", &["action"]));
    let who = Value::Map(vec![("name", "Zé".into())]);
    assert!(ui.set("menu", "who", who));
    assert!(ui.set("menu", "full", false));
    assert!(ui.set("menu", "maps", vec![map("dm3", 3, true)]));
    assert!(!ui.set("nothing", "who", 1), "no such model");
    assert!(ui.open("nothing.rml").is_none());
    let page = ui.open("page.rml").unwrap();

    let (mut drawn, mut known) = (Drawn::default(), HashMap::new());
    ui.render(&mut drawn);
    assert!(drawn.overlay.draws.is_empty(), "hidden");
    ui.show(page, true);
    ui.render(&mut drawn);
    take(&mut drawn, &mut known);
    sound(&drawn.overlay, &known);
    assert_eq!(ui.inner(page, "#go").as_deref(), Some("Jogar"));
    assert_eq!(ui.inner(page, "#count").as_deref(), Some("1"));
    assert!(
        drawn.overlay.draws.iter().any(|d| d.mode[0] == 1.0),
        "gradient"
    );
    let two = known.values().find(|p| (p.w, p.h) == (2, 1)).unwrap();
    assert_eq!(two.rgba, [128, 128, 128, 128, 10, 20, 30, 255]);
    let charset = known
        .iter()
        .find(|(_, p)| p.w == p.h && p.rgba.iter().all(|&b| b == 255));
    let charset = *charset.unwrap().0;
    let glyphs = drawn.overlay.draws.iter().find(|d| d.picture == charset);
    assert_eq!(glyphs.unwrap().count, 12, "two letters");

    // the same again draws the same, and costs no picture
    let first = drawn.overlay.clone();
    ui.render(&mut drawn);
    assert_eq!(drawn.overlay, first);
    assert!(drawn.changes.is_empty());

    // what the client says reaches the page
    let many: Vec<Value> = (0..9).map(|i| map(&format!("e{i}"), i, false)).collect();
    assert!(ui.set("menu", "maps", many));
    assert!(!ui.set("menu", "maps", 3), "another kind");
    ui.render(&mut drawn);
    assert_eq!(ui.inner(page, "#count").as_deref(), Some("9"));
    assert_eq!(ui.inner(page, "#list p").as_deref(), Some("e0 0"));
    let list = ui.place(page, "#list").unwrap();
    assert_eq!((list.x, list.y, list.view), (10.0, 100.0, 60.0));
    assert!(list.content >= 270.0);
    assert!(ui.scroll(page, "#list", 100.0));
    assert_eq!(ui.place(page, "#list").unwrap().scroll, 100.0);
    assert!(ui.place(page, "#nobody").is_none() && !ui.class(page, "#nobody", "a", true));

    // and what the player does reaches the client
    ui.mouse(20, 20);
    assert_eq!(ui.under("n").as_deref(), Some("here"));
    ui.button(true);
    ui.button(false);
    let action = Event::Action {
        model: "menu".into(),
        name: "action".into(),
        kind: "click".into(),
        tag: "button".into(),
        args: vec!["play".into(), "Zé".into(), "7".into()],
    };
    assert_eq!(ui.events(), [action]);
    ui.mouse(20, 310);
    ui.button(true);
    ui.button(false);
    let changed = Event::Changed {
        model: "menu".into(),
        name: "full".into(),
    };
    assert!(ui.events().contains(&changed));
    assert_eq!(ui.get("menu", "full"), Some(&Value::Bool(true)));
    assert_eq!(ui.under("n"), None);

    let name = escaped("<b>&\"");
    assert!(ui.set_inner(page, "#count", &name));
    assert!(ui.style(page, "#count", "font-size", "40dp"));
    assert!(ui.class(page, "", "league", true));
    ui.resize(2560, 1440);
    ui.render(&mut drawn);
    take(&mut drawn, &mut known);
    sound(&drawn.overlay, &known);

    ui.close(page);
    ui.close(page);
    ui.render(&mut drawn);
    assert!(drawn.overlay.draws.is_empty());
    drop(ui);
    drop(Ui::new(Box::new(Pages(Words::default())), 640, 480).unwrap()); // and again
}

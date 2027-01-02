use super::{Screens, Value};
use qwcore::demo::{item_clock::KINDS, moments::Moments};

#[derive(Default)]
pub struct Player {
    pub name: String,
    pub cmd: String,
    pub frags: String,
    pub health: String,
    pub armor: String,
    pub arms: String,
    pub on: bool,
    pub head: bool,
    pub dead: bool,
}
#[derive(Default)]
pub struct Watch {
    pub live: bool,
    pub demo: bool,
    pub automatic: bool,
    pub free: bool,
    pub paused: bool,
    pub title: String,
    pub time: f64,
    pub length: f64,
    pub speed: f64,
    pub can_split: bool,
    pub views: i32,
    pub director: bool,
    pub split: String,
    pub hud: bool,
    pub heat: i32,
    pub xray: i32,
    pub map3d: bool,
    pub hud_off: String,
    pub players: Vec<Player>,
}
fn clock(time: f64) -> String {
    let t = time as i32;
    format!("{}:{:02}", t / 60, t % 60)
}
impl Screens {
    pub fn watch(&mut self, w: &Watch, data: Option<&Moments>) -> Result<(), &'static str> {
        let view = row!("on"=>w.live||w.demo,"live"=>w.live,"demo"=>w.demo,"auto_on"=>w.automatic,"free"=>w.free,"paused"=>w.paused,
            "title"=>w.title.clone(),"time"=>clock(w.time),"length"=>clock(w.length),"speed"=>format!("{}x",w.speed),"can_split"=>w.can_split,
            "views"=>w.views,"director"=>w.director,"split"=>if w.views>1{w.split.as_str()}else{""},"hud"=>w.hud,"heat"=>w.heat,"xray"=>w.xray,"map3d"=>w.map3d);
        let pieces=[("score","Score"),("clock","Clock"),("feed","Kills"),("team","Teams"),("stats","Health"),("weapons","Weapons"),("ammo","Ammo"),("powerup","Powerups"),("pov","Name"),("map","Map")].map(|(id,name)|row!("name"=>self.translated(name),"cmd"=>format!("viewer_hud {id}"),"on"=>!w.hud_off.contains(&format!(" {id} "))));
        let players=w.players.iter().map(|p|row!("name"=>p.name.clone(),"cmd"=>p.cmd.clone(),"frags"=>p.frags.clone(),"health"=>p.health.clone(),"armor"=>p.armor.clone(),"arms"=>p.arms.clone(),"on"=>p.on,"head"=>p.head,"dead"=>p.dead)).collect::<Vec<_>>();
        let (mut line, mut moments, mut ticks, mut events) = (vec![], vec![], vec![], vec![]);
        let kind = self.text("event_kind");
        if w.demo && w.length > 0. {
            let mut count = [0_u64; 40];
            if let Some(data) = data {
                for (time, _) in &data.deaths {
                    count[((time.max(0.) / w.length * 40.) as usize).min(39)] += 1;
                }
                let left = |t: f64| format!("{:.2}%", (t / w.length).clamp(0., 1.) * 100.);
                for (i, m) in data.moments.iter().enumerate() {
                    let mut what = self.translated(match m.kind {
                        'q' => "Quad",
                        'p' => "Pentagram",
                        'r' => "Ring",
                        'm' => "Mark",
                        _ => "",
                    });
                    if m.frags != 0 {
                        if !what.is_empty() {
                            what.push_str(", ")
                        }
                        what += &format!(
                            "{} {}",
                            m.frags,
                            self.translated(if m.frags == 1 { "frag" } else { "frags" })
                        );
                    }
                    moments.push(row!("cmd"=>format!("demo_jump_moment {i}"),"time"=>clock(m.time),"kind"=>m.kind.to_string(),"who"=>m.who.clone(),"what"=>what,"left"=>left(m.time),"past"=>w.time>=m.time));
                }
                for taken in &data.taken {
                    let key = KINDS.get(taken.item).ok_or("unknown item")?.key;
                    let name = match key {
                        "ra" => "Red armour",
                        "ya" => "Yellow armour",
                        "ga" => "Green armour",
                        "mh" => "Mega health",
                        "rl" => "Rocket launcher",
                        _ => "Lightning gun",
                    };
                    let e = row!("cmd"=>format!("demo_jump {}",(taken.time as i32).saturating_sub(3).max(0)),"time"=>clock(taken.time),"kind"=>format!("i-{key}"),"who"=>taken.who.clone(),"what"=>self.translated(name),"left"=>left(taken.time),"past"=>w.time>=taken.time);
                    if matches!(key, "ra" | "mh") {
                        ticks.push(e.clone())
                    }
                    if kind == "items" {
                        events.push(e)
                    }
                }
                if kind.is_empty() {
                    events = moments.clone()
                } else if kind != "items" {
                    let me = w
                        .players
                        .iter()
                        .rev()
                        .find(|p| p.on)
                        .map_or("", |p| p.name.as_str());
                    for (k, (time, d)) in data.deaths.iter().enumerate() {
                        if kind == "mine" && (me.is_empty() || d.killer != me && d.victim != me) {
                            continue;
                        }
                        let mut gun = d.weapon.clone();
                        if gun.len() < 4 && gun != "axe" {
                            gun.make_ascii_uppercase()
                        }
                        let whom = if d.killer.is_empty() || d.suicide {
                            String::new()
                        } else if d.victim.is_empty() {
                            self.translated("teammate")
                        } else {
                            d.victim.clone()
                        };
                        if !gun.is_empty() && !whom.is_empty() {
                            gun.push_str("  ")
                        }
                        events.push(row!("cmd"=>format!("demo_jump_kill {k}"),"time"=>clock(*time),"kind"=>if kind=="mine" && d.killer!=me{"p"}else{"k"},"who"=>if d.killer.is_empty(){d.victim.clone()}else{d.killer.clone()},"what"=>gun+&whom,"left"=>"","past"=>w.time>=*time));
                    }
                }
            }
            let most = count.iter().copied().max().unwrap_or(1).max(1);
            for (k, n) in count.into_iter().enumerate() {
                let time = w.length * k as f64 / 40.;
                line.push(row!("cmd"=>format!("demo_jump {}",time as i32),"past"=>w.time>=time,"high"=>format!("{}dp",4+34*n/most)));
            }
        }
        self.ui.set("menu", "watch", view);
        self.ui.set("menu", "watch_players", players);
        self.ui.set("menu", "hud_pieces", Vec::from(pieces));
        for (name, values) in [
            ("segments", line),
            ("moments", moments),
            ("events", events),
            ("item_ticks", ticks),
        ] {
            self.ui.set("menu", name, values);
        }
        Ok(())
    }
}

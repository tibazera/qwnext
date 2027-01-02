use super::{Screens, Settings, Value};
use qwcore::{
    client::looks::PLAYER_COLORS,
    net::browser::{Person, ServerInfo, server_matches, words_match},
};

#[derive(Default)]
pub struct Demo {
    pub path: String,
    pub name: String,
    pub folder: String,
    pub date: String,
    pub size: String,
}
impl Demo {
    fn row(&self, sel: bool) -> Value {
        row!("path"=>self.path.clone(),"name"=>self.name.clone(),"folder"=>self.folder.clone(),"date"=>self.date.clone(),"size"=>self.size.clone(),"sel"=>sel)
    }
    fn matches(&self, q: &str) -> bool {
        words_match(&format!("{} {} {}", self.name, self.folder, self.date), q)
    }
}
fn person(p: &Person) -> Value {
    let shirt = |c: i32| {
        format!(
            "#{:06x}",
            PLAYER_COLORS[(c.max(0) as usize).min(PLAYER_COLORS.len() - 1)].1
        )
    };
    row!("name"=>p.name.clone(),"team"=>p.team.clone(),"frags"=>p.frags.to_string(),"ping"=>p.ping.to_string(),"top"=>shirt(p.top),"bottom"=>shirt(p.bottom))
}
impl Screens {
    pub fn translated(&self, text: &str) -> String {
        self.look
            .borrow()
            .words
            .0
            .get(text)
            .cloned()
            .unwrap_or_else(|| text.to_owned())
    }
    pub fn set_demos(&mut self, demos: Vec<Demo>, hub: bool) {
        if !hub {
            self.ui.set(
                "menu",
                "recent",
                demos
                    .iter()
                    .take(4)
                    .map(|d| d.row(false))
                    .collect::<Vec<_>>(),
            );
        }
        self.ui.set("menu", "demo_hub", hub);
        self.demos = demos;
        self.filter_demos();
    }
    pub(super) fn filter_demos(&mut self) {
        let q = self.text("demo_query");
        let list: Vec<_> = self.demos.iter().filter(|d| d.matches(&q)).collect();
        let at = list
            .iter()
            .position(|d| d.path == self.demo_sel)
            .unwrap_or(0);
        self.ui.set(
            "menu",
            "demos",
            list.iter()
                .enumerate()
                .map(|(i, d)| d.row(i == at))
                .collect::<Vec<_>>(),
        );
    }
    pub fn selected_demo(&mut self) -> Option<&str> {
        let q = self.text("demo_query");
        let mut list = self.demos.iter().filter(|d| d.matches(&q));
        list.clone()
            .find(|d| d.path == self.demo_sel)
            .or_else(|| list.next())
            .map(|d| d.path.as_str())
    }
    pub fn move_demo(&mut self, by: isize) {
        let q = self.text("demo_query");
        let list: Vec<_> = self.demos.iter().filter(|d| d.matches(&q)).collect();
        if list.is_empty() {
            return;
        }
        let at = list
            .iter()
            .position(|d| d.path == self.demo_sel)
            .unwrap_or(0);
        self.demo_sel = list[at.saturating_add_signed(by).min(list.len() - 1)]
            .path
            .clone();
        self.filter_demos();
    }
    pub fn move_server(&mut self, by: isize) {
        if self.addresses.is_empty() {
            return;
        }
        let at = self
            .addresses
            .iter()
            .position(|s| s == &self.current)
            .unwrap_or(0);
        self.selected =
            self.addresses[at.saturating_add_signed(by).min(self.addresses.len() - 1)].clone();
    }
    pub fn selected_server(&self) -> &str {
        &self.current
    }
    fn shot(&mut self, map: &str) -> String {
        if !map.is_empty()
            && map
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'_' | b'-'))
        {
            for ext in ["jpg", "png", "tga"] {
                let path = format!("textures/levelshots/{map}.{ext}");
                if self.ui.host().file(&path).is_some() {
                    return format!("game:{path}");
                }
            }
        }
        String::new()
    }
    pub fn servers(&mut self, servers: &[ServerInfo], settings: &Settings, browsing: bool) {
        let page = self.text("page");
        let cast = matches!(page.as_str(), "league" | "cast");
        let tiles = !cast && settings.vars.get("menu_serverview") != Some("list");
        let filter = self.text("filter");
        let query = self.text("query");
        let mut up = vec![];
        let mut best: Option<&ServerInfo> = None;
        let (mut answered, mut playing) = (0_usize, 0_i64);
        for s in servers {
            if s.ping_ms < 0
                || s.map.is_empty()
                || (page == "league"
                    && !format!("{} {}", s.name, s.named)
                        .to_ascii_lowercase()
                        .contains("qwleague"))
            {
                continue;
            }
            answered += 1;
            playing += i64::from(s.players);
            let addr = if s.named.is_empty() {
                s.addr.to_string()
            } else {
                s.named.clone()
            };
            let fav = settings.favourites.contains(&addr);
            if s.players > 0
                && s.players < s.max_players
                && best.is_none_or(|b| s.ping_ms < b.ping_ms)
            {
                best = Some(s)
            }
            if tiles && filter == "all" && query.is_empty() && s.players == 0 && !fav {
                continue;
            }
            let matches = match filter.as_str() {
                "players" => s.players != 0,
                "fav" => fav,
                "all" => true,
                m => m == s.mode,
            };
            if if cast {
                s.players == 0
            } else {
                !matches || !server_matches(s, &query)
            } {
                continue;
            }
            up.push((s, addr, fav));
        }
        let sort = self.text("sort");
        let by = if cast {
            "players"
        } else if tiles {
            "ping"
        } else {
            &sort
        };
        let asc = tiles || (!cast && self.ui.get("menu", "sort_up") == Some(&Value::Bool(true)));
        up.sort_by(|(x, _, xf), (y, _, yf)| {
            let (p, q) = if asc { (x, y) } else { (y, x) };
            yf.cmp(xf)
                .then_with(|| match by {
                    "name" => p.name.cmp(&q.name),
                    "map" => p.map.cmp(&q.map),
                    "mode" => p.mode.cmp(&q.mode),
                    "state" => p.match_status.cmp(&q.match_status),
                    "ping" => p.ping_ms.cmp(&q.ping_ms),
                    _ => p.players.cmp(&q.players),
                })
                .then(x.ping_ms.cmp(&y.ping_ms))
        });
        let shown = if cast {
            12
        } else if tiles {
            48
        } else {
            150
        };
        self.addresses = up.iter().take(shown).map(|r| r.1.clone()).collect();
        self.current = if cast {
            String::new()
        } else if up.iter().any(|r| r.1 == self.selected) {
            self.selected.clone()
        } else {
            self.addresses.first().cloned().unwrap_or_default()
        };
        let mut cards = vec![];
        let mut sel = empty_card();
        let mut quick = empty_card();
        if let Some(b) = best {
            quick.set("addr", b.addr.to_string());
            quick.set("mode", b.mode.clone());
            quick.set("map", b.map.clone());
            quick.set("ping", format!("{} ms", b.ping_ms));
        }
        let total = up.len();
        for (i, (s, addr, fav)) in up.into_iter().enumerate() {
            let selected = !cast && addr == self.current;
            if i >= shown && !selected {
                continue;
            }
            let mut c = empty_card();
            let people: Vec<_> = s.people.iter().filter(|p| !p.spectator).collect();
            let w = s.people.len() - people.len();
            c.set(
                "name",
                if s.name.is_empty() {
                    addr.clone()
                } else {
                    s.name.clone()
                },
            );
            c.set("addr", addr);
            c.set("map", s.map.clone());
            c.set("mode", s.mode.clone());
            c.set("roster", s.roster.clone());
            c.set("qtv", s.qtv.clone());
            c.set("players", format!("{}/{}", s.players, s.max_players));
            c.set("ping", format!("{} ms", s.ping_ms));
            c.set(
                "pcol",
                match s.ping_ms {
                    ..40 => "#5fd38a",
                    40..80 => "#bfd159",
                    80..140 => "#f2a640",
                    _ => "#ff6b5e",
                },
            );
            c.set(
                "state",
                if s.match_status.contains("min left") {
                    s.match_status
                        .replacen("min left", &self.translated("min left"), 1)
                } else {
                    self.translated(&s.match_status)
                },
            );
            c.set(
                "live",
                s.match_status.contains("left") || s.match_status.contains("Countdown"),
            );
            c.set("sel", selected);
            c.set("fav", fav);
            c.set("busy", s.players > 0);
            if w > 0 {
                c.set("watching", w.to_string());
            }
            c.set(
                "watch",
                s.rules
                    .get("maxspectators")
                    .and_then(|v| v.parse::<usize>().ok())
                    .is_some_and(|slots| slots > w),
            );
            if tiles || selected {
                c.set("shot", self.shot(&s.map));
            }
            if tiles {
                c.set(
                    "fill",
                    format!(
                        "{}%",
                        (i64::from(s.players) * 100)
                            .checked_div(i64::from(s.max_players))
                            .unwrap_or(0)
                    ),
                );
                let mut teams = vec![];
                for p in &people {
                    if !teams.contains(&p.team.as_str()) {
                        teams.push(p.team.as_str())
                    }
                }
                let two = teams.len() == 2 && !teams.contains(&"");
                let (mut left, mut right, mut extra) = (vec![], vec![], 0);
                for p in &people {
                    let side = if if two {
                        p.team == teams[0]
                    } else {
                        left.len() < 4
                    } {
                        &mut left
                    } else {
                        &mut right
                    };
                    if side.len() < 4 {
                        side.push(person(p))
                    } else {
                        extra += 1
                    }
                }
                if extra > 0
                    && let Some(last) = right.last_mut().or_else(|| left.last_mut())
                {
                    *last = row!("name"=>format!("+{} {}",extra+1,self.translated("more")),"team"=>"","frags"=>"","ping"=>"","top"=>"","bottom"=>"");
                }
                c.set("left", left);
                c.set("right", right);
            }
            if selected {
                sel = c.clone();
                let watchers = s
                    .people
                    .iter()
                    .filter(|p| p.spectator)
                    .map(|p| p.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                self.ui.set("menu", "watchers", watchers);
                self.ui.set(
                    "menu",
                    "people",
                    people.into_iter().map(person).collect::<Vec<_>>(),
                );
                let mut rules = vec![];
                for (label, key) in [
                    ("Time limit", "timelimit"),
                    ("Frag limit", "fraglimit"),
                    ("Deathmatch", "deathmatch"),
                    ("Teamplay", "teamplay"),
                    ("Max FPS", "maxfps"),
                    ("Antilag", "sv_antilag"),
                    ("Spectator slots", "maxspectators"),
                    ("KTX", "ktxver"),
                    ("Server", "*version"),
                    ("Administrator", "*admin"),
                ] {
                    if let Some(v) = s.rules.get(key).filter(|v| !v.is_empty()) {
                        rules.push(row!("key"=>self.translated(label),"value"=>format!("{v}{}",if key=="timelimit"{" min"}else{""})));
                    }
                }
                self.ui.set("menu", "rules", rules);
            }
            if i < shown {
                cards.push(c)
            }
        }
        self.ui.set(
            "menu",
            "view",
            if settings.vars.get("menu_serverview") == Some("list") {
                "list"
            } else {
                "cards"
            },
        );
        self.ui.set(
            "menu",
            if cast {
                "crowd"
            } else if tiles {
                "tiles"
            } else {
                "servers"
            },
            cards,
        );
        self.ui.set("menu", "sel", sel);
        self.ui.set("menu", "quick", quick);
        let t = |s: &str| self.translated(s);
        let mut status = if browsing && answered == 0 {
            t("Querying servers...")
        } else if servers.is_empty() {
            t("No servers: check the network and click Refresh.")
        } else {
            format!("{answered} {}, {playing} {}", t("servers"), t("playing"))
        };
        if !cast && answered > 0 && total != answered {
            status = format!("{total} {}  ·  {status}", t("in this search"));
        }
        if !cast && total > 150 {
            status += &format!(" ({} 150)", t("showing"))
        }
        self.ui.set("menu", "browse", status);
    }
}

impl Value {
    fn set(&mut self, key: &str, value: impl Into<Value>) {
        if let Self::Map(fields) = self
            && let Some((_, v)) = fields.iter_mut().find(|(name, _)| *name == key)
        {
            *v = value.into()
        }
    }
}

pub(super) fn empty_card() -> Value {
    super::group(
        "addr name map mode players ping roster state watching shot tint pcol fill qtv",
        "live sel fav busy watch",
        "left right",
    )
}

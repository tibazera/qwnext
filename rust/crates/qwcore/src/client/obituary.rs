//! Who killed whom, read from the lines that the servers print (KTX, KTPro and the original game).

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    /// The one after killed the one before.
    By,
    Kills,
    Alone,
    Suicide,
    /// A teammate, who is not named, killed them.
    Mate,
    KillsMate,
}
use Kind::{Alone, By, Kills, KillsMate, Mate, Suicide};

const LINES: &[(Kind, &str, &str, &str)] = &[
    (By, " was ax-murdered by ", "", "axe"),
    (By, " was axed to pieces by ", "", "axe"),
    (By, " chewed on ", "'s boomstick", "sg"),
    (By, " was lead poisoned by ", "", "sg"),
    (By, " ate 2 loads of ", "'s buckshot", "ssg"),
    (By, " ate 8 loads of ", "'s buckshot", "ssg"),
    (By, " was nailed by ", "", "ng"),
    (By, " was body pierced by ", "", "ng"),
    (By, " was punctured by ", "", "sng"),
    (By, " was perforated by ", "", "sng"),
    (By, " was ventilated by ", "", "sng"),
    (By, " was straw-cuttered by ", "", "sng"),
    (By, " eats ", "'s pineapple", "gl"),
    (By, " was gibbed by ", "'s grenade", "gl"),
    (By, " rides ", "'s rocket", "rl"),
    (By, " was gibbed by ", "'s rocket", "rl"),
    (By, " was brutalized by ", "'s quad rocket", "rl"),
    (By, " was smeared by ", "'s quad rocket", "rl"),
    (Kills, " rips ", " a new one", "rl"),
    (By, " accepts ", "'s shaft", "lg"),
    (By, " accepts ", "'s discharge", "lg"),
    (By, " drains ", "'s batteries", "lg"),
    (By, " gets a natural disaster from ", "", "lg"),
    (By, " was railed by ", "", "rail"),
    (By, " was instagibbed by ", "", "rail"),
    (By, " was telefragged by ", "", "tele"),
    (Mate, " was telefragged by his teammate", "", "tele"),
    (Mate, " was telefragged by her teammate", "", "tele"),
    (By, " softens ", "'s fall", "stomp"),
    (By, " tried to catch ", "", "stomp"),
    (By, " was crushed by ", "", "stomp"),
    (By, " was jumped by ", "", "stomp"),
    (By, " was literally stomped into particles by ", "", "stomp"),
    (Kills, " stomps ", "", "stomp"),
    (Mate, " was crushed by his teammate", "", "stomp"),
    (Mate, " was crushed by her teammate", "", "stomp"),
    (Mate, " was jumped by his teammate", "", "stomp"),
    (Mate, " was jumped by her teammate", "", "stomp"),
    (Kills, " squishes ", "", "squish"),
    (KillsMate, " squished a teammate", "", "squish"),
    (Alone, " was squished", "", "squish"),
    (KillsMate, " mows down a teammate", "", "team"),
    (KillsMate, " checks his glasses", "", "team"),
    (KillsMate, " checks her glasses", "", "team"),
    (KillsMate, " gets a frag for the other team", "", "team"),
    (KillsMate, " loses another friend", "", "team"),
    (Suicide, " tries to put the pin back in", "", "gl"),
    (Suicide, " becomes bored with life", "", "rl"),
    (Suicide, " discovers blast radius", "", "rl"),
    (Suicide, " electrocutes himself", "", "lg"),
    (Suicide, " electrocutes herself", "", "lg"),
    (Suicide, " railcutes himself", "", "rail"),
    (Suicide, " railcutes herself", "", "rail"),
    (Suicide, " discharges into the slime", "", "lg"),
    (Suicide, " discharges into the lava", "", "lg"),
    (Suicide, " discharges into the water", "", "lg"),
    (Suicide, " heats up the water", "", "lg"),
    (Suicide, " suicides", "", ""),
    (Alone, " sleeps with the fishes", "", "water"),
    (Alone, " sucks it down", "", "water"),
    (Alone, " gulped a load of slime", "", "slime"),
    (Alone, " can't exist on slime alone", "", "slime"),
    (Alone, " burst into flames", "", "lava"),
    (Alone, " turned into hot slag", "", "lava"),
    (Alone, " visits the Volcano God", "", "lava"),
    (Alone, " cratered", "", "fall"),
    (Alone, " fell to his death", "", "fall"),
    (Alone, " fell to her death", "", "fall"),
    (Alone, " blew up", "", "trap"),
    (Alone, " was spiked", "", "trap"),
    (Alone, " was zapped", "", "trap"),
    (Alone, " ate a lavaball", "", "trap"),
    (Alone, " died", "", ""),
    (Alone, " tried to leave", "", ""),
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Obituary {
    /// Empty: nobody (a fall, lava), or a teammate that the line does not name.
    pub killer: String,
    pub victim: String,
    /// `axe`, `sg`... `lg`, or `tele`, `stomp`, `squish`, `rail`, `water`, `slime`, `lava`, `fall`, `trap`, `team`, or nothing.
    pub weapon: &'static str,
    pub suicide: bool,
    pub teamkill: bool,
}

/// `None`: not the death of one of `names`, the players as they are printed.
pub fn read(line: &str, names: &[String]) -> Option<Obituary> {
    let line = line.trim_end();
    for a in names.iter().filter(|n| !n.is_empty()) {
        let Some(rest) = line.strip_prefix(a.as_str()) else {
            continue;
        };
        for &(kind, before, after, weapon) in LINES {
            let Some(tail) = rest.strip_prefix(before) else {
                continue;
            };
            let (a, none) = (a.clone(), String::new());
            if !matches!(kind, By | Kills) {
                if !tail.is_empty() {
                    continue;
                }
                let (killer, victim) = if kind == KillsMate {
                    (a, none)
                } else {
                    (none, a)
                };
                return Some(Obituary {
                    killer,
                    victim,
                    weapon,
                    suicide: kind == Suicide,
                    teamkill: matches!(kind, Mate | KillsMate),
                });
            }
            for b in names.iter().filter(|n| !n.is_empty()) {
                let Some(end) = tail.strip_prefix(b.as_str()) else {
                    continue;
                };
                // KTX closes the lines of instagib with a "!", and writes "s' rocket" after a name that ends in s
                let end = end.strip_suffix('!').unwrap_or(end);
                let short = after.strip_prefix("'s");
                let short = short.is_some_and(|s| end.strip_prefix('\'') == Some(s));
                if end != after && !short {
                    continue;
                }
                let (killer, victim) = if kind == By {
                    (b.clone(), a)
                } else {
                    (a, b.clone())
                };
                return Some(Obituary {
                    killer,
                    victim,
                    weapon,
                    ..Default::default()
                });
            }
        }
    }
    None
}

/// The `r_tracker_color_*` of a death: whether the killer and the victim are of our side, and whether they are us. `lost`:
/// an enemy who kills himself is bad news, for who counts the frags that he did not get.
pub fn news(o: &Obituary, ours: [bool; 2], us: [bool; 2], lost: bool) -> &'static str {
    let nobody = o.victim.is_empty();
    match () {
        () if o.suicide && (us[1] || nobody && us[0]) => "suicide",
        () if o.suicide && (ours[1] || nobody && ours[0]) != lost => "bad",
        () if o.suicide => "good",
        () if o.teamkill && (ours[0] || ours[1]) => "tkbad",
        () if o.teamkill => "tkgood",
        () if us[0] => "myfrag",
        () if us[1] => "fragonme",
        () if ours[0] => "good",
        () if ours[1] => "bad",
        () => "",
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    Taken,
    Dropped,
    Captured,
}

/// What somebody did with a flag, in the lines of CTF.
pub fn read_flag(line: &str, names: &[String]) -> Option<(String, Flag)> {
    const WORDS: [(&str, Flag); 10] = [
        (" captured ", Flag::Captured),
        (" capped ", Flag::Captured),
        (" got ", Flag::Taken),
        (" took ", Flag::Taken),
        (" has taken ", Flag::Taken),
        (" grabbed ", Flag::Taken),
        (" stole ", Flag::Taken),
        (" lost ", Flag::Dropped),
        (" tossed ", Flag::Dropped),
        (" dropped ", Flag::Dropped),
    ];
    let known = names.iter().filter(|n| !n.is_empty());
    let known = known.filter(|n| {
        line.strip_prefix(n.as_str())
            .is_some_and(|r| r.starts_with(' '))
    });
    let who = known.max_by_key(|n| n.len())?;
    let rest = line[who.len()..].to_lowercase();
    if !rest.contains(" flag") && !rest.contains(" key") {
        return None;
    }
    let what = WORDS.iter().find(|(word, _)| rest.starts_with(word))?;
    Some((who.clone(), what.1))
}

/// The name of so many frags in a row. `exact`: only in the moment that it is reached.
pub fn streak(frags: u32, exact: bool) -> Option<&'static str> {
    const NAMES: [(u32, &str); 6] = [
        (100, "teh chet"),
        (50, "the master now"),
        (20, "godlike"),
        (15, "unstoppable"),
        (10, "on a rampage"),
        (5, "on a killing spree"),
    ];
    let (least, name) = NAMES.iter().find(|(n, _)| frags >= *n)?;
    (!exact || frags == *least).then_some(name)
}

/// Where a name stands in a line as a word: a player called "a" is not in "ate".
fn word(line: &str, name: &str, from: usize) -> Option<usize> {
    let letter = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let places = line.get(from..)?.match_indices(name).map(|(i, _)| i + from);
    let mut whole = places.filter(|&i| {
        !letter(line[..i].chars().next_back()) && !letter(line[i + name.len()..].chars().next())
    });
    whole.next()
}

/// The line with the colours of the two who are in it (`scr_coloredfrags`), as the codes of ezQuake.
pub fn color_names(line: &str, a: (&str, Option<[u8; 3]>), b: (&str, Option<[u8; 3]>)) -> String {
    // the longer first: it may hold the other
    let (first, second) = if b.0.len() > a.0.len() {
        (b, a)
    } else {
        (a, b)
    };
    let mut line = line.to_owned();
    let mut taken = 0..0;
    for (name, color) in [first, second] {
        let Some(color) = color.filter(|_| !name.is_empty()) else {
            continue;
        };
        let mut at = word(&line, name, 0);
        if at.is_some_and(|i| i < taken.end && i + name.len() > taken.start) {
            at = word(&line, name, taken.end);
        }
        let Some(at) = at else {
            continue;
        };
        // a dark shirt is not to be read on a dark ground
        let most = u32::from(color.into_iter().max().unwrap_or(0).max(1));
        let light = |c: u8| match u32::from(c) {
            c if most < 200 => (c * 200 / most / 16).min(15),
            c => c / 16,
        };
        let [r, g, b] = color.map(light);
        let part = format!("&c{r:x}{g:x}{b:x}{name}&r");
        line.replace_range(at..at + name.len(), &part);
        if taken.is_empty() {
            taken = at..at + part.len();
        }
    }
    line
}

/// The map that somebody asked for, in the lines of a vote.
pub fn voted_map(line: &str) -> Option<&str> {
    let after = [" suggests map ", " would rather play on "];
    let after = after.iter().find_map(|w| Some(line.split_once(w)?.1))?;
    after
        .split([' ', '\r', '\n'])
        .next()
        .filter(|m| !m.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deaths() {
        let names = ["k1l", "boss", "a"].map(str::to_owned);
        let death = |line| read(line, &names).map(|o| (o.killer, o.victim, o.weapon));
        let of = |k: &str, v: &str, w| Some((k.to_owned(), v.to_owned(), w));
        assert_eq!(death("k1l rides boss' rocket\n"), of("boss", "k1l", "rl"));
        assert_eq!(death("a accepts k1l's shaft"), of("k1l", "a", "lg"));
        assert_eq!(death("k1l rips a a new one"), of("k1l", "a", "rl"));
        assert_eq!(death("boss cratered"), of("", "boss", "fall"));
        assert_eq!(death("someone cratered"), None);
        assert_eq!(death("k1l rides a's rocket launcher"), None);
        assert!(read("a squished a teammate", &names).is_some_and(|o| o.teamkill));
    }

    #[test]
    fn what_the_tracker_says() {
        let o = |killer: &str, victim: &str, suicide| Obituary {
            killer: killer.into(),
            victim: victim.into(),
            suicide,
            ..Default::default()
        };
        assert_eq!(
            news(&o("a", "b", false), [true, false], [true, false], false),
            "myfrag"
        );
        assert_eq!(news(&o("", "b", true), [false; 2], [false; 2], true), "bad");
        assert_eq!(news(&o("a", "b", false), [false; 2], [false; 2], false), "");
        assert_eq!(streak(5, true), Some("on a killing spree"));
        assert_eq!(
            (streak(6, true), streak(12, false)),
            (None, Some("on a rampage"))
        );
        let names = ["k1l", "k1l two"].map(str::to_owned);
        assert_eq!(
            read_flag("k1l two got the BLUE flag", &names),
            Some(("k1l two".into(), Flag::Taken))
        );
        assert_eq!(read_flag("k1l got the mail", &names), None);
        assert_eq!(voted_map("k1l suggests map dm6 \n"), Some("dm6"));
    }

    #[test]
    fn colored_names() {
        let (red, dark) = (Some([255, 0, 0]), Some([0, 0, 50]));
        assert_eq!(
            color_names("a ate a's rocket", ("a", red), ("", None)),
            "&cf00a&r ate a's rocket"
        );
        assert_eq!(
            color_names("ab rides a's rocket", ("a", red), ("ab", dark)),
            "&c00cab&r rides &cf00a&r's rocket"
        );
        assert_eq!(
            color_names("nobody here", ("a", red), ("b", red)),
            "nobody here"
        );
    }
}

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
}

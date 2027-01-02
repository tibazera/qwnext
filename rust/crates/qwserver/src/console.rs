//! The console of the server: variables, commands waiting to run, and who reads what they print.
use super::*;

/// Variables are kept as text; names do not tell capitals apart.
#[derive(Default)]
pub struct Cvars(std::collections::BTreeMap<Vec<u8>, Vec<u8>>);
impl Cvars {
    pub fn text(&self, name: &[u8]) -> &[u8] {
        let found = self.0.get(&name.to_ascii_lowercase());
        found.map_or(&[], Vec::as_slice)
    }
    pub fn get(&self, name: &[u8]) -> f32 {
        number(self.text(name))
    }
    pub fn has(&self, name: &[u8]) -> bool {
        self.0.contains_key(&name.to_ascii_lowercase())
    }
    fn set(&mut self, name: &[u8], text: &[u8]) -> bool {
        let name = name.to_ascii_lowercase();
        let room = self.0.len() < 4096 || self.0.contains_key(&name);
        room && name.len() <= 64 && text.len() <= 1024 && {
            self.0.insert(name, text.to_vec());
            true
        }
    }
}
/// The number a text starts with, 0 for none.
pub(super) fn number(text: &[u8]) -> f32 {
    let text = text.trim_ascii_start();
    let end = text
        .iter()
        .position(|c| !c.is_ascii_digit() && !b"+-.eE".contains(c));
    let mut text = &text[..end.unwrap_or(text.len())];
    while !text.is_empty() {
        if let Some(x) = std::str::from_utf8(text).ok().and_then(|s| s.parse().ok()) {
            return x;
        }
        text = &text[..text.len() - 1]
    }
    0.
}
/// A number as a variable keeps it, `%.8g`.
pub(super) fn written(x: f32) -> Vec<u8> {
    let x = f64::from(x);
    let text = format!("{x:.7e}");
    let (digits, power) = text.split_once('e').unwrap_or((&text, "0"));
    let power: i32 = power.parse().unwrap_or_default();
    let short = |s: &str| match s.contains('.') {
        true => s.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => s.to_owned(),
    };
    match power {
        -4..8 => short(&format!("{x:.*}", (7 - power) as usize)),
        _ => {
            let sign = if power < 0 { '-' } else { '+' };
            format!("{}e{sign}{:02}", short(digits), power.abs())
        }
    }
    .into_bytes()
}

/// The command being run: its words, and all after the first as it was typed.
#[derive(Clone, Default)]
pub(super) struct Args {
    pub words: Vec<Vec<u8>>,
    pub rest: Vec<u8>,
}
impl Args {
    pub fn new(line: &[u8]) -> Self {
        let mut args = Self::default();
        let mut at = 0;
        loop {
            at += line[at..].iter().take_while(|&&c| c <= b' ').count();
            if at == line.len() || line[at..].starts_with(b"//") {
                break;
            }
            if args.words.len() == 1 {
                args.rest = line[at..].trim_ascii_end().to_vec()
            }
            if line[at] == b'"' {
                at += 1;
                let n = line[at..].iter().take_while(|&&c| c != b'"').count();
                args.words.push(line[at..at + n].to_vec());
                at = (at + n + 1).min(line.len())
            } else {
                let n = line[at..].iter().take_while(|&&c| c > b' ').count();
                args.words.push(line[at..at + n].to_vec());
                at += n
            }
        }
        args
    }
    pub fn get(&self, i: usize) -> &[u8] {
        self.words.get(i).map_or(&[], Vec::as_slice)
    }
}

/// The variables everybody in the server is told of.
const TOLD: [&[u8]; 13] = [
    b"maxfps",
    b"fraglimit",
    b"timelimit",
    b"teamplay",
    b"maxclients",
    b"maxspectators",
    b"deathmatch",
    b"watervis",
    b"hostname",
    b"sv_antilag",
    b"pm_ktjump",
    b"pm_airstep",
    b"sv_safestrafe",
];
/// In the order of `movevars`.
const MOVEVARS: [&[u8]; 9] = [
    b"sv_gravity",
    b"sv_stopspeed",
    b"sv_maxspeed",
    b"sv_spectatormaxspeed",
    b"sv_accelerate",
    b"sv_airaccelerate",
    b"sv_wateraccelerate",
    b"sv_friction",
    b"sv_waterfriction",
];
impl World {
    pub(super) fn first_cvars(&mut self) {
        // As ezquakesv has them: the rules look for some, and do without what is not here.
        for (name, text) in [
            ("deathmatch", "3"),
            ("teamplay", "0"),
            ("timelimit", "0"),
            ("fraglimit", "0"),
            ("samelevel", "1"),
            ("skill", "1"),
            ("coop", "0"),
            ("maxclients", "24"),
            ("maxspectators", "8"),
            ("maxfps", "77"),
            ("hostname", "QWNext"),
            ("pausable", "0"),
            ("serverdemo", ""),
            ("qws_name", "QWNext"),
            ("qws_fullname", "QWNext"),
            ("qws_version", env!("CARGO_PKG_VERSION")),
            ("qws_buildnum", "unknown"),
            ("qws_platform", std::env::consts::OS),
            ("qws_builddate", "unknown"),
            ("qws_homepage", "https://github.com/tibazera/qwnext"),
            // What the rules say of themselves.
            ("qwm_name", ""),
            ("qwm_fullname", ""),
            ("qwm_version", ""),
            ("qwm_buildnum", ""),
            ("qwm_platform", ""),
            ("qwm_builddate", ""),
            ("qwm_homepage", ""),
            ("sv_antilag", "0"),
            ("sv_loadentfiles", "0"),
            ("sv_loadentfiles_dir", ""),
            ("sv_local_addr", ""),
            ("sv_login", "0"),
            ("sv_maxrate", "0"),
            ("sv_minping", "0"),
            ("sv_mod_extensions", "2"),
            ("sv_paused", "0"),
            ("sv_pr2references", "0"),
            ("sv_safestrafe", "0"),
            ("sv_sayteam_to_spec", "1"),
            ("sv_silentrecord", "0"),
            ("sv_specprint", "0"),
            ("sv_spectalk", "1"),
            ("sv_unfake", "1"),
        ] {
            self.cvars.set(name.as_bytes(), text.as_bytes());
        }
        for (name, x) in MOVEVARS.iter().zip(self.movevars) {
            self.cvars.set(name, &written(x));
        }
    }
    /// The variables as another map left them.
    pub(super) fn keep(&mut self, cvars: Cvars) {
        for (name, text) in cvars.0 {
            self.set(&name, &text)
        }
    }
    /// Gives a variable its value, and to whoever depends on it.
    pub fn set(&mut self, name: &[u8], text: &[u8]) {
        if !self.cvars.set(name, text) {
            return;
        }
        let name = name.to_ascii_lowercase();
        if let Some(i) = MOVEVARS.iter().position(|n| *n == name) {
            self.movevars[i] = number(text)
        }
        if name == b"sv_safestrafe" {
            self.safe_strafe = number(text) as i32
        }
        if TOLD.contains(&&name[..]) {
            self.tell_info(&name, text)
        }
    }
    /// The same as the rules do it: they cannot make a variable this way, and try, to know whether it is there.
    pub(super) fn change(&mut self, name: &[u8], text: &[u8]) {
        if self.cvars.has(name) {
            self.set(name, text)
        }
    }
    /// A key of the server, and the players told of it.
    pub(super) fn tell_info(&mut self, key: &[u8], text: &[u8]) {
        let before = self.serverinfo.clone();
        let text = if text == b"0" { b"" } else { text };
        if !info::set_key_within(&mut self.serverinfo, key, text, 512) || before == self.serverinfo
        {
            return;
        }
        let mut b = Writer::default();
        b.u8(52);
        b.string(key);
        b.string(text);
        self.reliable.add(&b.bytes)
    }
    /// What the console says: to whoever asked for it, or to the log.
    pub(super) fn print(&mut self, text: &[u8]) {
        match &mut self.output {
            Some(out) if out.len() + text.len() <= 1 << 16 => out.extend(text),
            Some(_) => {}
            None => self.event(Event::Print(text.to_vec())),
        }
    }
    /// Something for the program around the server. One that never looks loses the oldest.
    pub(super) fn event(&mut self, event: Event) {
        if self.events.len() >= 256 {
            self.events.remove(0);
        }
        self.events.push(event)
    }
    /// A line for the corner of the screen of a player.
    pub(super) fn tell(&mut self, i: usize, level: i32, text: &[u8]) {
        if self.active[i] {
            self.direct[i].add(&line(level, text))
        }
    }
    /// Puts commands after those already waiting. They run with the next frame.
    pub fn console(&mut self, text: &[u8]) -> Result<()> {
        if self.commands.len() + text.len() > 1 << 20 {
            return Err(error("command overflow"));
        }
        self.commands.extend(text);
        Ok(())
    }
    fn next_command(&mut self) -> Option<Vec<u8>> {
        if self.commands.is_empty() {
            return None;
        }
        let (mut quoted, mut comment, mut end) = (false, false, self.commands.len());
        for (i, &c) in self.commands.iter().enumerate() {
            quoted ^= c == b'"' && !comment;
            comment |= !quoted && self.commands[i..].starts_with(b"//");
            if c == b'\n' || (c == b';' && !quoted && !comment) {
                end = i;
                break;
            }
        }
        let rest = self.commands.split_off((end + 1).min(self.commands.len()));
        let mut line = std::mem::replace(&mut self.commands, rest);
        line.truncate(end);
        Some(line)
    }
}
pub(super) fn line(level: i32, text: &[u8]) -> Vec<u8> {
    let mut b = Writer::default();
    b.u8(8);
    b.u8(level as u8);
    b.string(&text[..text.len().min(1023)]);
    b.bytes
}
/// Runs what waits, and what that asks for.
pub(super) fn run(v: &mut impl Game, w: &mut World) -> Result<()> {
    for _ in 0..100_000 {
        let Some(line) = w.next_command() else {
            return Ok(());
        };
        // The player whose command led here still reads its own words afterwards.
        let args = std::mem::replace(&mut w.args, Args::new(&line));
        let done = command(v, w, &line);
        w.args = args;
        done?
    }
    Err(error("commands without end"))
}
/// What `text` prints when it runs now.
pub(super) fn answer(v: &mut impl Game, w: &mut World, text: &[u8]) -> Result<Vec<u8>> {
    run(v, w)?;
    w.console(text)?;
    let before = w.output.replace(vec![]);
    let done = run(v, w);
    let said = std::mem::replace(&mut w.output, before).unwrap_or_default();
    done.map(|()| said)
}
fn command(v: &mut impl Game, w: &mut World, line: &[u8]) -> Result<()> {
    let args = w.args.clone();
    let (name, key, value) = (args.get(0).to_ascii_lowercase(), args.get(1), args.get(2));
    let count = args.words.len();
    match &name[..] {
        b"" => {}
        b"set" | b"seta" if count > 2 => w.set(key, value),
        b"echo" => w.print(&[&args.rest[..], b"\n"].concat()),
        b"serverinfo" if count < 2 => {
            let info = w.serverinfo.clone();
            for (key, value) in info::pairs(&info) {
                w.print(&[&key[..], b" ", &value, b"\n"].concat())
            }
        }
        b"serverinfo" if count > 2 && !key.starts_with(b"*") => {
            if TOLD.contains(&&key.to_ascii_lowercase()[..]) {
                w.set(key, value)
            } else {
                w.tell_info(key, value)
            }
        }
        b"localinfo" if count > 2 => {
            if value.is_empty() {
                w.localinfo.remove(key);
            } else if w.localinfo.len() < 4096 {
                w.localinfo.insert(key.to_vec(), value.to_vec());
            }
        }
        b"exec" if count > 1 => {
            let path = String::from_utf8_lossy(key).replace('\\', "/");
            let text = w.files.as_ref().and_then(|f| f.read(&path, false, 0));
            let Some(mut text) = text.filter(|t| t.len() <= 1 << 20) else {
                w.print(format!("couldn't exec {path}\n").as_bytes());
                return Ok(());
            };
            text.retain(|&c| c != b'\r');
            text.push(b'\n');
            text.extend(std::mem::take(&mut w.commands));
            w.commands = text
        }
        b"map" | b"changelevel" if count > 1 => w.next_map = Some(args.rest.clone()),
        b"mod" => {
            let (this, other) = (v.i(w.g.this)?, v.i(w.g.other)?);
            v.set_one(w.g.this, 0)?;
            v.set_one(w.g.other, 0)?;
            let done = v.run(w, Call::Console);
            v.set_i(w.g.this, this)?;
            v.set_i(w.g.other, other)?;
            done?;
        }
        _ if w.cvars.has(&name) => {
            if count > 1 {
                w.set(&name, key)
            } else {
                let text = w.cvars.text(&name).to_vec();
                w.print(&[b"\"", &name[..], b"\" is \"", &text, b"\"\n"].concat())
            }
        }
        _ => w.event(Event::Command(line.to_vec())),
    }
    Ok(())
}

/// Messages that must arrive, in packets no longer than one may be.
#[derive(Default)]
pub struct Mail(Vec<Vec<u8>>);
impl Mail {
    /// ponytail: a message written piece by piece may end in the next packet; the games send whole ones by `multicast`.
    pub(super) fn add(&mut self, bytes: &[u8]) {
        if bytes.is_empty() {
            return;
        }
        if let Some(last) = self.0.last_mut()
            && last.len() + bytes.len() <= 1450
        {
            last.extend(bytes)
        } else if self.0.len() < 64 {
            self.0.push(bytes.to_vec())
        } // else nobody takes it: what comes now is lost, as the rest will be
    }
    pub(super) fn clear(&mut self) {
        self.0.clear()
    }
    pub fn packets(&self) -> &[Vec<u8>] {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_numbers() {
        let a = Args::new(b" say  \"hi; there\"  you // no");
        assert_eq!(a.words, [&b"say"[..], b"hi; there", b"you"]);
        assert_eq!(a.rest, b"\"hi; there\"  you // no");
        assert_eq!(Args::new(b"x \"open").words, [&b"x"[..], b"open"]);
        assert_eq!(number(b" -1.5abc"), -1.5);
        assert_eq!(number(b"2e"), 2.);
        assert_eq!(number(b"e"), 0.);
        assert_eq!(written(320.), b"320");
        assert_eq!(written(0.5), b"0.5");
        assert_eq!(written(0.1), b"0.1");
        assert_eq!(written(0.49972534), b"0.49972534");
        assert_eq!(written(1e10), b"1e+10");
        assert_eq!(written(-0.00001234), b"-1.234e-05");
        assert_eq!(written(0.), b"0");
    }
}

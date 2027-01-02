//! QuakeWorld master/status reply parsers and accent-insensitive server search
//! matching `src/net/browser.cpp`.

use std::collections::BTreeMap;

use crate::net::qtv::QtvAddress;
use crate::net::udp::Addr;

pub const DEFAULT_MASTERS: [&str; 3] = [
    "master.quakeworld.nu:27000",
    "qwmaster.fodquake.net:27000",
    "master.quakeservers.net:27000",
];

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Person {
    pub name: String,
    pub team: String,
    pub frags: i32,
    pub ping: i32,
    pub top: i32,
    pub bottom: i32,
    pub spectator: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerInfo {
    pub addr: Addr,
    pub name: String,
    pub map: String,
    pub mode: String,
    pub match_status: String,
    pub people: Vec<Person>,
    pub rules: BTreeMap<String, String>,
    pub roster: String,
    pub players: i32,
    pub max_players: i32,
    pub qtv: String,
    pub named: String,
    pub ping_ms: i32,
}
impl Default for ServerInfo {
    fn default() -> Self {
        Self {
            addr: Addr::default(),
            name: String::new(),
            map: String::new(),
            mode: String::new(),
            match_status: String::new(),
            people: Vec::new(),
            rules: BTreeMap::new(),
            roster: String::new(),
            players: 0,
            max_players: 0,
            qtv: String::new(),
            named: String::new(),
            ping_ms: -1,
        }
    }
}

fn has_header(d: &[u8], kind: u8) -> bool {
    d.len() >= 5 && d[0] == 0xff && d[1] == 0xff && d[2] == 0xff && d[3] == 0xff && d[4] == kind
}

fn qw_readable(text: &str) -> String {
    qw_readable_bytes(text.chars().map(|c| c as u8))
}
fn qw_readable_bytes(bytes: impl IntoIterator<Item = u8>) -> String {
    const LOW: &[u8] = b".____._______>..[]0123456789.<=>\0\0\0";
    let mut out = String::new();
    for raw in bytes {
        if raw == 10 || raw == 13 {
            continue;
        }
        let c = raw & 0x7f;
        if c < 32 {
            out.push(char::from(LOW[usize::from(c)]));
        } else if c < 127 {
            out.push(char::from(c));
        }
    }
    out
}
fn info_value(info: &str, key: &str) -> String {
    let mut i = 0usize;
    let bytes = info.as_bytes();
    while i < bytes.len() && bytes[i] == b'\\' {
        let Some(ke_rel) = info[i + 1..].find('\\') else {
            break;
        };
        let ke = i + 1 + ke_rel;
        let ve = info[ke + 1..]
            .find('\\')
            .map_or(bytes.len(), |r| ke + 1 + r);
        if &info[i + 1..ke] == key {
            return info[ke + 1..ve].to_string();
        }
        i = ve;
    }
    String::new()
}

fn info_pairs(info: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut i = 0usize;
    let bytes = info.as_bytes();
    while i < bytes.len() && bytes[i] == b'\\' && out.len() < 128 {
        let Some(ke_rel) = info[i + 1..].find('\\') else {
            break;
        };
        let ke = i + 1 + ke_rel;
        let ve = info[ke + 1..]
            .find('\\')
            .map_or(bytes.len(), |r| ke + 1 + r);
        out.entry(qw_readable(&info[i + 1..ke]))
            .or_insert_with(|| qw_readable(&info[ke + 1..ve]));
        i = ve;
    }
    out
}

fn bounded_int(s: &str, lo: i32, hi: i32) -> i32 {
    if s.starts_with('+') {
        return 0;
    }
    s.parse::<i32>()
        .ok()
        .filter(|v| (lo..=hi).contains(v))
        .unwrap_or(0)
}

/// Only public unicast IPv4 addresses are accepted from master replies.
pub fn public_unicast(a: Addr) -> bool {
    let b = a.ip;
    if b[0] == 0 || b[0] == 10 || b[0] == 127 || b[0] >= 224 {
        return false;
    }
    if b[0] == 169 && b[1] == 254 {
        return false;
    }
    if b[0] == 172 && (b[1] & 0xf0) == 16 {
        return false;
    }
    if b[0] == 192 && b[1] == 168 {
        return false;
    }
    if b[0] == 100 && (b[1] & 0xc0) == 64 {
        return false;
    }
    if b[0] == 198 && (b[1] & 0xfe) == 18 {
        return false;
    }
    if b[0] == 192 && b[1] == 88 && b[2] == 99 {
        return false;
    }
    if b[0] == 192 && b[1] == 0 && (b[2] == 0 || b[2] == 2) {
        return false;
    }
    if (b[0] == 198 && b[1] == 51 && b[2] == 100) || (b[0] == 203 && b[1] == 0 && b[2] == 113) {
        return false;
    }
    true
}

/// Parses a master server reply (`\xff\xff\xff\xffd\n` + 6-byte IPv4:port entries).
pub fn parse_master_reply(data: &[u8]) -> Vec<Addr> {
    let mut out = Vec::new();
    if !has_header(data, b'd')
        || data.len() < 6
        || data[5] != b'\n'
        || !(data.len() - 6).is_multiple_of(6)
    {
        return out;
    }
    for chunk in data[6..].as_chunks::<6>().0 {
        let a = Addr {
            ip: [chunk[0], chunk[1], chunk[2], chunk[3]],
            port: [chunk[4], chunk[5]],
        };
        if a.port_host() != 0 && public_unicast(a) {
            out.push(a);
        }
    }
    out
}

/// Parses a connectionless `status` reply (`\xff\xff\xff\xffn\...`).
pub fn parse_status_reply(data: &[u8], out: &mut ServerInfo) -> bool {
    if !has_header(data, b'n') {
        return false;
    }
    let body: String = data[5..].iter().map(|byte| char::from(*byte)).collect();
    let (info, rest) = match body.find('\n') {
        Some(nl) => (&body[..nl], Some(&body[nl + 1..])),
        None => (body.as_ref(), None),
    };
    if !info.starts_with('\\') {
        return false;
    }
    out.name = qw_readable(&info_value(info, "hostname"));
    out.map = qw_readable(&info_value(info, "map"));
    out.match_status = qw_readable(&info_value(info, "status"));
    out.max_players = bounded_int(&info_value(info, "maxclients"), 1, 255);
    if out.max_players == 0 {
        return false;
    }
    let teamplay = bounded_int(&info_value(info, "teamplay"), 0, 1 << 20);
    out.mode = if out.max_players == 2 {
        "1on1"
    } else if teamplay == 0 {
        "ffa"
    } else if out.max_players == 4 {
        "2on2"
    } else if out.max_players == 8 {
        "4on4"
    } else {
        "team"
    }
    .to_string();
    out.rules = info_pairs(info);
    if let Some(m) = out.rules.get("mode")
        && !m.is_empty()
        && m.len() <= 12
    {
        out.mode = m.clone();
    }
    out.people.clear();
    out.qtv.clear();
    out.players = 0;
    out.roster.clear();
    let Some(lines) = rest else {
        return true;
    };

    let mut roster: Vec<(i32, String)> = Vec::new();
    for line in lines.split('\n') {
        if let Some(_qtv_rest) = line.strip_prefix("qtv ") {
            if let Some(b) = line.rfind('"')
                && b > 0
                && let Some(a) = line[..b].rfind('"')
                && let Some(to) = QtvAddress::parse(&line[a + 1..b])
                && !to.stream.is_empty()
            {
                out.qtv = format!("{}@{}", to.stream, to.host);
            }
            continue;
        }
        let Some(q) = line.find('"') else {
            continue;
        };
        let mut quoted = Vec::new();
        let mut colors = String::new();
        let mut cursor = Some(q);
        while let Some(a) = cursor
            && quoted.len() < 3
        {
            let Some(b_rel) = line[a + 1..].find('"') else {
                break;
            };
            let b = a + 1 + b_rel;
            quoted.push(&line[a + 1..b]);
            if quoted.len() == 2 {
                colors = line[b + 1..].chars().take(16).collect();
            }
            cursor = line[b + 1..].find('"').map(|r| b + 1 + r);
        }
        let mut fields = line[..q].split_whitespace();
        let id = fields.next().and_then(|v| v.parse::<i32>().ok());
        let parsed_frags = fields.next().and_then(|v| v.parse::<i32>().ok());
        let elapsed = fields.next().and_then(|v| v.parse::<i32>().ok());
        let parsed_ping = fields.next().and_then(|v| v.parse::<i32>().ok());
        let frags = if id.is_some() {
            parsed_frags.unwrap_or(0)
        } else {
            0
        };
        let ping = if id.is_some() && parsed_frags.is_some() && elapsed.is_some() {
            parsed_ping.unwrap_or(0)
        } else {
            0
        };
        if q != 0 && !quoted.is_empty() && out.people.len() < 64 {
            let spec = quoted[0].starts_with("\\s\\");
            let raw_name = if spec { &quoted[0][3..] } else { quoted[0] };
            let mut color_iter = colors
                .split_whitespace()
                .filter_map(|t| t.parse::<i32>().ok());
            let (top, bottom) = match (color_iter.next(), color_iter.next()) {
                (Some(t), Some(b)) => (t.clamp(0, 34), b.clamp(0, 34)),
                _ => (0, 0),
            };
            out.people.push(Person {
                name: qw_readable_bytes(crate::proto::plain_name(
                    &raw_name.chars().map(|c| c as u8).collect::<Vec<_>>(),
                )),
                team: quoted.get(2).map(|t| qw_readable(t)).unwrap_or_default(),
                frags,
                ping,
                top,
                bottom,
                spectator: spec,
            });
        }
        if q > 0 && !quoted.is_empty() && !quoted[0].starts_with("\\s\\") {
            out.players += 1;
            roster.push((frags, qw_readable(quoted[0])));
        }
        if out.players > out.max_players {
            return false;
        }
    }

    out.people.sort_by(|a, b| {
        if a.spectator != b.spectator {
            a.spectator.cmp(&b.spectator)
        } else {
            b.frags.cmp(&a.frags)
        }
    });
    roster.sort_by_key(|a| std::cmp::Reverse(a.0));
    out.roster = roster
        .iter()
        .map(|(f, n)| format!("{n} {f}"))
        .collect::<Vec<_>>()
        .join(" \u{00b7} ");
    true
}

fn plain(s: &str) -> String {
    const BASE: &[u8] = b"aaaaaaaceeeeiiiidnooooo*ouuuuypsaaaaaaaceeeeiiiidnooooo/ouuuuypy";
    let bytes = s.as_bytes();
    let mut out = String::with_capacity(s.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let c = bytes[i];
        if c == 0xc3 && i + 1 < bytes.len() && (0x80..=0xbf).contains(&bytes[i + 1]) {
            out.push(BASE[(bytes[i + 1] - 0x80) as usize] as char);
            i += 2;
        } else {
            out.push((c as char).to_ascii_lowercase());
            i += 1;
        }
    }
    out
}

/// Returns `true` when every whitespace-separated word of `query` appears in `text`,
/// ignoring ASCII case and Latin-1/Portuguese accents.
pub fn words_match(text: &str, query: &str) -> bool {
    let all = plain(text);
    plain(query).split_whitespace().all(|w| all.contains(w))
}

pub fn server_matches(s: &ServerInfo, query: &str) -> bool {
    let mut all = format!("{}\n{}\n{}\n{}", s.name, s.map, s.mode, s.addr);
    if let Some(hp) = s.rules.get("hostport") {
        all.push('\n');
        all.push_str(hp);
    }
    for p in &s.people {
        all.push('\n');
        all.push_str(&p.name);
        all.push('\n');
        all.push_str(&p.team);
    }
    words_match(&all, query)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn master_and_status_parsing_and_search() {
        let mut master = Vec::from(&b"\xff\xff\xff\xffd\n"[..]);
        // Public IP 1.2.3.4:27500
        master.extend_from_slice(&[1, 2, 3, 4]);
        master.extend_from_slice(&27500u16.to_be_bytes());
        // Loopback 127.0.0.1:27500 (filtered out)
        master.extend_from_slice(&[127, 0, 0, 1]);
        master.extend_from_slice(&27500u16.to_be_bytes());
        let addrs = parse_master_reply(&master);
        assert_eq!(addrs.len(), 1);
        assert_eq!(addrs[0].to_string(), "1.2.3.4:27500");

        let status = b"\xff\xff\xff\xffn\\hostname\\S\xe3o Paulo QW\\map\\dm6\\maxclients\\4\\teamplay\\2\n1 12 10 15 \"tibazera\" \"base\" 4 13 \"red\"\n2 S 5 20 \"\\s\\spec\" \"base\" 0 0\nqtv 1 \"match\" \"4@qtv.example:28000\" 3\n";
        let mut info = ServerInfo::default();
        assert!(parse_status_reply(status, &mut info));
        assert_eq!(info.map, "dm6");
        assert_eq!(info.mode, "2on2");
        assert_eq!(info.players, 1);
        assert_eq!(info.people.len(), 2);
        assert_eq!(info.qtv, "4@qtv.example:28000");
        assert_eq!(info.roster, "tibazera 12");
        assert!(words_match("São Paulo DM6", "sao dm6"));
        assert!(server_matches(&info, "tiba dm6 red"));
    }
}

//! The `f_` questions of the chat, and our answers. Every answer says QWNext and experimental: nothing here pretends to be
//! another client or a certified one.

/// The question of a line: alone, or with numbers after it, as ezQuake accepts.
pub fn request(chat: &str) -> Option<&'static str> {
    let known = [
        "f_version",
        "f_system",
        "f_modified",
        "f_ruleset",
        "f_server",
    ];
    known.into_iter().find(|name| {
        chat.strip_prefix(name).is_some_and(|rest| {
            rest.chars()
                .all(|c| c.is_ascii_digit() || c.is_ascii_whitespace())
        })
    })
}

#[derive(Clone, Debug, Default)]
pub struct Facts {
    pub cpu: String,
    pub gpu: String,
    pub ram_mb: u64,
    /// What does not look as Quake's: "weapons", "items"...
    pub modified: Vec<&'static str>,
    pub ruleset: String,
    pub server: String,
}

/// Names from the system go into a line of the console.
fn clean(text: &str, most: usize) -> String {
    let good = |c: &char| (' '..='~').contains(c) && !"\"\\;$%&{}".contains(*c);
    text.chars().filter(good).take(most).collect()
}

/// What to say.
pub fn reply(request: &str, f: &Facts) -> Option<String> {
    let head = format!("{{&cf80QWNext {}&r &cfd0Experimental&r", crate::VERSION);
    let system = clean(std::env::consts::OS, 16);
    let rest = match request {
        "f_version" => format!("&c0ffRust&r &c6cf{system}&r:&c888Vulkan&r"),
        "f_system" => format!(
            "&c6cf{system}&r, &c0f8{}&r, {} GB, &cf6f{}&r",
            clean(&f.cpu, 48),
            (f.ram_mb + 512) / 1024,
            clean(&f.gpu, 48)
        ),
        "f_modified" if f.modified.is_empty() => {
            "&c0f0game's own looks chosen&r &c888(files not checked)&r".to_owned()
        }
        "f_modified" => format!(
            "&cf44modified looks:&r {} &c888(files not checked)&r",
            f.modified.join(", ")
        ),
        "f_ruleset" => format!(
            "ruleset &c0ff{}&r &c888(not certified)&r",
            clean(&f.ruleset, 24)
        ),
        "f_server" if !f.server.is_empty() => format!("server &c0ff{}&r", clean(&f.server, 64)),
        _ => return None,
    };
    Some(format!("{head} {rest}}}"))
}

#[cfg(target_os = "linux")]
fn told(file: &str, key: &str) -> Option<String> {
    let text = std::fs::read_to_string(file).ok()?;
    let line = text.lines().find(|l| l.starts_with(key))?;
    Some(line.split_once(':')?.1.trim().to_owned())
}

/// The name of the processor.
#[cfg(target_arch = "x86_64")]
pub fn cpu_name() -> String {
    use std::arch::x86_64::__cpuid;
    // the leaves of the name are on every processor of 64 bits that runs Vulkan; the first call says so
    if __cpuid(0x8000_0000).eax < 0x8000_0004 {
        return "unknown CPU".to_owned();
    }
    let leaves = (0..3).flat_map(|i| {
        let r = __cpuid(0x8000_0002 + i);
        [r.eax, r.ebx, r.ecx, r.edx]
    });
    let bytes: Vec<u8> = leaves.flat_map(u32::to_le_bytes).collect();
    let name = bytes.split(|b| *b == 0).next().unwrap_or_default();
    String::from_utf8_lossy(name).trim().to_owned()
}

#[cfg(not(target_arch = "x86_64"))]
pub fn cpu_name() -> String {
    "unknown CPU".to_owned()
}

/// The memory of this computer, 0 when nobody tells.
#[cfg(target_os = "linux")]
pub fn ram_mb() -> u64 {
    let total = told("/proc/meminfo", "MemTotal");
    let kb = total.and_then(|t| t.split(' ').next()?.parse::<u64>().ok());
    kb.unwrap_or(0) / 1024
}

#[cfg(not(target_os = "linux"))]
pub fn ram_mb() -> u64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn questions() {
        assert_eq!(request("f_version"), Some("f_version"));
        assert_eq!(request("f_version 123"), Some("f_version"));
        assert_eq!(request("f_versions"), None);
        assert_eq!(request("say f_version"), None);
    }

    #[test]
    fn answers_tell_the_truth() {
        let mut f = Facts {
            cpu: "a \"cpu\"; quit".into(),
            gpu: "card".into(),
            ram_mb: 16300,
            ruleset: "default".into(),
            ..Default::default()
        };
        for q in ["f_version", "f_system", "f_modified", "f_ruleset"] {
            let text = reply(q, &f).unwrap();
            assert!(text.contains("QWNext") && text.contains("Experimental"));
            assert!(!text.contains(['"', ';', '$', '%', '\\']), "{text}");
        }
        assert!(reply("f_system", &f).unwrap().contains("16 GB"));
        assert_eq!(reply("f_server", &f), None);
        f.modified.push("weapons");
        assert!(
            reply("f_modified", &f)
                .unwrap()
                .contains("looks:&r weapons")
        );
        assert!(!cpu_name().is_empty());
    }
}

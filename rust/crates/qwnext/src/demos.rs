//! The recordings of this computer: where they are, and the bar that plays them.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use qwcore::demo::{DemoPlayer, Format};

use crate::ui::{ACCENT, FAINT, Face, LIFTED, LINE, Rect, TEXT, Ui, WHITE, style};

/// Of the folder of the game. The first is where new ones go.
const FOLDERS: [&str; 5] = ["qwnext/demos", "qw/demos", "demos", "id1/demos", "qw"];
const ENDINGS: [&str; 4] = [".qwd", ".mvd", ".qwd.gz", ".mvd.gz"];
const MOST: usize = 5000;

pub struct DemoFile {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub made: SystemTime,
}

impl DemoFile {
    /// In days before now.
    pub fn age(&self) -> u64 {
        let past = SystemTime::now().duration_since(self.made);
        past.map_or(0, |p| p.as_secs() / 86_400)
    }
}

fn look_in(folder: &Path, deep: u8, all: &mut Vec<DemoFile>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(about) = entry.metadata() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        if about.is_dir() && deep > 0 {
            look_in(&entry.path(), deep - 1, all);
        } else if about.is_file() && Format::of(&name).is_some() && all.len() < MOST {
            all.push(DemoFile {
                path: entry.path(),
                name,
                size: about.len(),
                made: about.modified().unwrap_or(SystemTime::UNIX_EPOCH),
            });
        }
    }
}

/// The newest first.
pub fn find_all(base: &Path) -> Vec<DemoFile> {
    let mut all = Vec::new();
    for (i, folder) in FOLDERS.iter().enumerate() {
        // the folder of the game itself has thousands of other files deeper in
        let deep = if i + 1 < FOLDERS.len() { 2 } else { 0 };
        look_in(&base.join(folder), deep, &mut all);
    }
    all.sort_by_key(|d| std::cmp::Reverse(d.made));
    all
}

/// The file that `playdemo NAME` means.
pub fn resolve(base: &Path, name: &str) -> Option<PathBuf> {
    let given = Path::new(name);
    let folders = FOLDERS.iter().map(|f| base.join(f));
    for folder in std::iter::once(base.to_owned()).chain(folders) {
        // a whole path stands as it is
        let file = folder.join(given);
        for ending in std::iter::once("").chain(ENDINGS) {
            let mut file = file.clone().into_os_string();
            file.push(ending);
            let file = PathBuf::from(file);
            if file.is_file() && Format::of(&file.to_string_lossy()).is_some() {
                return Some(file);
            }
        }
    }
    None
}

/// Where a new recording goes. Never one that is there. `None`: not a fit name.
pub fn new_file(base: &Path, name: &str) -> Option<PathBuf> {
    let name = name.trim_end_matches(".qwd");
    let fit = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | ' ');
    if name.is_empty() || name.len() > 100 || !name.chars().all(fit) {
        return None;
    }
    let folder = base.join(FOLDERS[0]);
    let names = std::iter::once(format!("{name}.qwd"));
    let mut names = names.chain((2..1000).map(|n| format!("{name}_{n}.qwd")));
    names.find_map(|n| {
        let file = folder.join(n);
        (!file.exists()).then_some(file)
    })
}

pub fn clock(seconds: f64) -> String {
    let whole = seconds.max(0.0) as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}

/// The line of the time in that bar.
pub fn track(ui: &Ui) -> Rect {
    [ui.size[0] / 2.0 - 264.0, 77.0, 420.0, 6.0]
}

/// The bar at the bottom while a recording plays. Gives the second to go to, when one was pressed.
pub fn bar(ui: &mut Ui, demo: &mut DemoPlayer) -> Option<f64> {
    let [w, _] = ui.size;
    let at = [w / 2.0 - 460.0, 54.0, 920.0, 52.0];
    ui.panel(at, 10.0, 0x0c0c10f0, LINE);
    let middle = at[1] + 26.0;
    let label = if demo.is_paused() { "Play" } else { "Pause" };
    if ui.button([at[0] + 10.0, at[1] + 9.0, 100.0, 34.0], label, true) {
        demo.pause(!demo.is_paused());
    }
    let (time, whole) = (demo.time(), demo.duration().max(0.1));
    let s = style(Face::MonoBold, 14.0, TEXT);
    ui.text_right(s, [at[0] + 180.0, middle], &clock(time));
    let track = track(ui);
    let part = (time / whole).clamp(0.0, 1.0) as f32;
    ui.round(track, 3.0, LIFTED);
    ui.round([track[0], track[1], track[2] * part, 6.0], 3.0, ACCENT);
    let knob = [track[0] + track[2] * part - 7.0, middle - 7.0, 14.0, 14.0];
    ui.round(knob, 7.0, WHITE);
    ui.text(s.color(FAINT), [at[0] + 632.0, middle], &clock(whole));
    let mut pen = at[0] + 700.0;
    for (label, speed) in [("0.5", 0.5), ("1", 1.0), ("2", 2.0), ("4", 4.0)] {
        let (next, pressed) = ui.chip([pen, middle - 16.0], label, demo.speed() == speed);
        pen = next;
        if pressed {
            demo.set_speed(speed);
        }
    }
    let pressed = ui.pressed([track[0] - 6.0, at[1], track[2] + 12.0, at[3]]);
    let part = (ui.mouse.at[0] - track[0]) / track[2];
    pressed.then(|| f64::from(part.clamp(0.0, 1.0)) * whole)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_new_recordings() {
        let base = Path::new("nowhere");
        let file = new_file(base, "dm3 final.qwd");
        assert_eq!(file, Some(base.join("qwnext/demos/dm3 final.qwd")));
        for bad in ["", "../x", "a/b", "a:b"] {
            assert_eq!(new_file(base, bad), None);
        }
    }
}

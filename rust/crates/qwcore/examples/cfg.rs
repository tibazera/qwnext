//! Synthetic config/console/script/import corpus runner matching `tools/compat/cfg.cpp`.

use qwcore::client::cfgimport::import_ez_cfg;
use qwcore::client::console::Console;
use qwcore::client::script::{evaluate, expand_names, if_command, link_command};
use qwcore::client::settings::Settings;

fn main() {
    let stmts = Console::statements("name \"a;b\"; fov 110 // ignored");
    println!("stmts\t{}", stmts.len());
    let w0 = Console::split(&stmts[0]);
    println!("split0\t{}\t{}\t{}", w0.len(), w0[0], w0[1]);

    let lookup = |k: &str| match k {
        "qt" => Some("\"".to_string()),
        "x" => Some("5".to_string()),
        _ => None,
    };
    println!("expand\t{}", expand_names("$qtdm2$qt", &lookup));
    println!(
        "eval\t{}",
        evaluate("2 + 3 * x", Some(&lookup)).unwrap_or_else(|| "-".to_string())
    );
    println!(
        "if\t{}",
        if_command(&["if", "5", ">", "2", "then", "echo", "ok", "else", "no"].map(String::from))
            .unwrap_or_else(|| "-".to_string())
    );
    println!("link\t{}", link_command("qw://example.com:27500/join"));

    let ez = "\
fov 150
cl_chasecam 1
noskins 2
teamtopcolor 4
teambottomcolor -1
bind w \"+forward\"
alias myshot \"impulse 7\"
exec other.cfg
unknown_cvar 42
";
    let imp = import_ez_cfg(ez, &["+forward".to_string(), "impulse".to_string()]);
    println!(
        "imp_counts\t{}\t{}\t{}\t{}\t{}\t{}",
        imp.commands.len(),
        imp.notes.len(),
        imp.aliases,
        imp.binds,
        imp.execs,
        imp.ignored.len()
    );
    for c in imp.commands {
        println!("imp_cmd\t{c}");
    }
    for n in imp.notes {
        println!("imp_note\t{n}");
    }
    for ig in imp.ignored {
        println!("imp_ign\t{ig}");
    }

    let s =
        Settings::parse("name tibazera\nfov 115\ncl_chasecam 1\nteamcolor 4 13\nbind f +forward\n");
    println!(
        "settings\t{}\t{}\t{}\t{}\t{}",
        s.name,
        s.fov,
        u8::from(s.chase_cam),
        Settings::colors_text(s.team_color),
        s.binds.get("f").map(String::as_str).unwrap_or("")
    );
}

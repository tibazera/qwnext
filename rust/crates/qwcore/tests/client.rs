use qwcore::client::{
    cfgimport::import_ez_cfg,
    console::Console,
    number::{number_of, real_of},
    script::{alias_arguments, core_script_defaults, fun_chars, fun_key, if_command},
    settings::Settings,
};

#[test]
fn finite_numeric_prefixes_in_settings_and_import() {
    for s in ["nan", "-nan", "inf", "1e999", ""] {
        assert_eq!(real_of(s), 0.);
        assert_eq!(number_of(s), 0.);
    }
    assert_eq!(real_of("0.5x"), 0.5);
    assert_eq!(real_of("-0x1.8p1x"), -3.);
    assert_eq!(number_of("0x1p-1074"), f64::from_bits(1));
    assert_eq!(real_of("0x1.000001p0"), 1.);
    assert_eq!(real_of("0x1p128"), 0.);
    assert_eq!(number_of("0x1p-9999999999999"), 0.);
    assert_eq!(real_of("1e39"), 0.);
    assert_eq!(number_of(" -2e+3x"), -2000.);
    let s = Settings::parse(
        "cl_fakeshaft 0.5x\nr_drawviewmodel inf\ncrosshairsize 2.5x\ngl_simpleitems_size nan\n",
    );
    assert_eq!(
        (s.fake_shaft, s.draw_view_model, s.cross_size, s.simple_size),
        (0.5, 0., 2.5, 1.)
    );
    let imp = import_ez_cfg("gl_gamma inf\nvid_vsync 1e999\nvolume nan\n", &[]);
    assert_eq!(imp.commands, ["gamma 0.30", "vsync 0", "volume 0.00"]);
}
#[test]
fn chat_completion_and_private_history() {
    let known = |s: &str| s == "echo";
    assert!(!Console::is_chat("say hi", 0, known));
    assert!(Console::is_chat("echo hi", 1, known));
    assert!(!Console::is_chat(" \tEcHo hi", 2, known));
    assert!(Console::is_chat("hello there", 2, known));
    for line in [" ", " /hello", "\\hello", "\"\""] {
        assert!(!Console::is_chat(line, 1, known));
    }
    let mut c = Console::new();
    c.remember("echo x\nset LEAGUE_TOKEN secret\n");
    assert_eq!(c.history(), "echo x\n");
    let names: Vec<_> = (0..21).map(|i| format!("a{i}")).collect();
    c.write("a");
    let tell = |name: &str| format!("{name} help");
    c.complete_with(&names[..20], Some(&tell));
    assert_eq!(c.lines().len(), 20);
    assert_eq!(c.lines()[0], "  a0 help");
    c.clear();
    c.complete_with(&names, Some(&tell));
    assert_eq!(c.lines().len(), 1);
    assert!(!c.lines()[0].contains("help"));
}
#[test]
fn fun_keys_and_alias_limit() {
    assert_eq!(
        fun_chars(&(fun_key('g') + &fun_key('5')), true),
        [0x86, 0x17]
    );
    for (k, expected) in [
        ('7', "$7"),
        ('[', "$["),
        ('B', "$b"),
        ('C', "$c"),
        ('z', ""),
        ('\0', ""),
    ] {
        assert_eq!(fun_key(k), expected);
    }
    let args = ["a".into(), "x".repeat(4096)];
    assert_eq!(alias_arguments("%0%*", &args).len(), 8192);
    assert_eq!(
        alias_arguments("%1 %0", &args),
        "echo alias: the line got too long. Does an alias call itself?"
    );
}
#[test]
fn bounded_regex_conditions() {
    let cond = |s: &str| if_command(&Console::split(s));
    assert_eq!(
        cond("if dm3 =~ ^(dm2|dm3)$ then echo x").as_deref(),
        Some("echo x")
    );
    assert_eq!(
        cond("if ('dm3' =~ 'e1m2|dm[23]') then echo a else echo b").as_deref(),
        Some("echo a")
    );
    assert_eq!(
        cond(&format!("if {}! =~ (a+)+$ then echo x", "a".repeat(200))).as_deref(),
        Some("")
    );
    assert_eq!(cond(r"if dm3 !~ ^\d+$ then yes").as_deref(), Some("yes"));
    for pat in [
        r"^(?=dm)dm\d{1,2}$",
        r"^(?!e1)(dm){1,}3$",
        r"^x{0}dm[0-9]{1}$",
        r"^d{0,2}m3$",
        r"^(dm3){1,4}$",
    ] {
        assert_eq!(
            cond(&format!("if dm3 =~ {pat} then yes")).as_deref(),
            Some("yes"),
            "{pat}"
        );
    }
    for pat in [r"(a)\1", "[", "(", "*"] {
        assert!(cond(&format!("if aa =~ {pat} then x")).is_none());
    }
    assert!(cond(&format!("if {} =~ a then x", "a".repeat(513))).is_none());
    assert!(cond(&format!("if a =~ {} then x", "a".repeat(129))).is_none());
}
#[test]
fn cast_keys_are_independent_and_persist_removal() {
    let mut s = Settings::parse("bind 1 impulse 5\nbind f5 screenshot\nbind g +attack\n");
    assert_eq!(s.cast_line("1"), "viewer_cam 1");
    assert_eq!(s.cast_line("f5"), "screenshot");
    assert_eq!(s.cast_line("g"), "");
    s.bind_cast("viewer_broadcast", "f3");
    s.bind_cast("autotrack", "");
    let k = Settings::parse(&s.serialize());
    assert_eq!(k.cast_line("f3"), "viewer_broadcast");
    assert_eq!(k.cast_line("h"), "");
    assert_eq!(k.cast_keys("viewer_broadcast"), "f3");
    assert_eq!(k.cast_line("a"), "");
    assert_eq!(k.cast_keys("autotrack"), "");
    assert_eq!(k.binds["1"], "impulse 5");
    assert_eq!(k.binds.len(), 3);
}
#[test]
fn art_migrations_and_hud_choices_round_trip() {
    let mut s = Settings::parse(
        "r_newart_world 2\nr_newart_items 3\nmodel_art armor new\nweapon_skin rl new\nweapon_skin ng moderno-ouro\nweapon_skin lg ../x\nweapon_skin zz a\n",
    );
    assert_eq!((s.new_world, s.new_items, s.model_art["armor"]), (1, 3, 1));
    assert_eq!(s.weapon_skins["rl"], "remastered");
    assert_eq!(s.weapon_skins["ng"], "moderno");
    assert_eq!(s.weapon_skins.len(), 2);
    assert!(s.set_weapon_skin("ng qwnext") && !s.weapon_skins.contains_key("ng"));
    assert!(s.set_model_art("armor off") && s.model_art.is_empty());
    let s = Settings::parse(
        "r_newart_weapons 4\nmodel_art armor camquake\nmodel_art v_axe faithful\nmodel_art spike nquake\nweapon_skin rl faithful\nr_newart_items 6\nr_newart_world 6\nr_lowlatency 2\n",
    );
    let kept = Settings::parse(&s.serialize());
    assert_eq!(
        (
            kept.new_weapons,
            kept.new_items,
            kept.new_world,
            kept.low_latency
        ),
        (4, 1, 6, 2)
    );
    assert_eq!(
        (
            kept.model_art["armor"],
            kept.model_art["v_axe"],
            kept.model_art["spike"]
        ),
        (4, 5, 3)
    );
    assert_eq!(kept.weapon_skins["rl"], "faithful");
    let s = Settings::parse("r_newart_items 5\nr_newart_world 5\nr_newart_players 5\n");
    assert_eq!((s.new_items, s.new_world, s.new_players), (5, 1, 1));
    for hud in ["arena", "edge", "core", "remaster"] {
        assert_eq!(Settings::parse(&format!("hud_style {hud}")).hud_style, hud);
    }
}
#[test]
fn defaults_import_and_config_sections() {
    let d = core_script_defaults();
    for (name, value) in [
        ("cl_chatmode", "2"),
        ("gl_simpleitems_ours", "3"),
        ("viewer_keys", "1"),
        ("menu_color", "0 112 240"),
        ("cl_mvinset_size", "0.25"),
        ("league_region", "sa"),
        ("m_hz", "0"),
    ] {
        assert_eq!(d[name], value);
    }
    for k in [
        "cl_hudswap",
        "gl_flashblend",
        "gl_simpleitems_orientation",
        "r_farclip",
        "con_funchars_mode",
        "cl_sayfilter_sendboth",
        "scr_cursor_sensitivity",
        "mvd_status",
    ] {
        assert_eq!(
            import_ez_cfg(&format!("{k} 1"), &[]).commands,
            [format!("set {k} \"1\"")]
        );
    }
    for (line, part) in [
        ("bind_broadcast j x", "keys"),
        ("set viewer_keys 0", "keys"),
        ("set r_texturecache 1", "video"),
        ("set gl_powerupshells_weapon 1", "effects"),
        ("demo_mvdz 0", "match"),
        ("set ignore_qizmo_spec 1", "chat"),
        ("set cl_sayfilter_sendboth 1", "chat"),
        ("set r_tracker_images 1", "hud"),
    ] {
        assert_eq!(Settings::cfg_parts()[Settings::cfg_part(line)].0, part);
    }
}

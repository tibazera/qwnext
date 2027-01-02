//! Made-up games matching tools/compat/scene.cpp.
use qwcore::{
    client::{
        camera::*,
        effects::{Effects, Style, trail_of},
        motion::{Motion, View},
        particles::Particles,
        scene::*,
    },
    proto::{
        effects::{Beam, TempEvent},
        entities::Entity,
        replacement::State,
        svc::Parser,
    },
    world::{
        Picture,
        bsp::{Lamp, WorldTexture},
        collision::Collision,
        sky::*,
    },
};
use std::{
    io::{self, Write},
    sync::Arc,
};

fn floats(w: &mut impl Write, values: &[f32]) -> io::Result<()> {
    for x in values {
        write!(w, " f{:08x}", x.to_bits())?;
    }
    Ok(())
}
fn bytes(w: &mut impl Write, values: &[u8]) -> io::Result<()> {
    for x in values {
        write!(w, "{x:02x}")?;
    }
    writeln!(w)
}
fn picture(w: &mut impl Write) -> Result<(), Box<dyn std::error::Error>> {
    for i in 0..48 {
        let x = i as f32;
        let look = SplitLook {
            kind: [Kind::Beside, Kind::Small, Kind::Above][i % 3],
            left: i & 4 != 0,
            top: i & 8 != 0,
            size: x * 0.015,
        };
        for n in 1..=4 {
            for k in 0..n {
                let [a, b, c, d] = view_part(k, n, 1333, 771, &look);
                writeln!(w, "part {a} {b} {c} {d}")?;
            }
        }
        let c = Camera {
            origin: [43., -24., 34.],
            angles: [x * 1.3, x * 17., x * -3.],
            fov_x: 60. + x,
            reach: 8000. + x,
            ..Camera::default()
        };
        let aspect = 1.2 + x * 0.01;
        let wide = Wide::new(x / 50., c.fov_x);
        let [u, v] = wide.place(-0.8, 0.47);
        write!(w, "camera")?;
        floats(
            w,
            &[
                part_fov(c.fov_x, aspect, 0.85),
                wide.tx,
                wide.edge,
                wide.zoom(),
                u,
                v,
            ],
        )?;
        floats(w, &view_projection(&c, aspect))?;
        floats(w, &from_picture(&c, aspect))?;
        writeln!(w)?;
    }
    let pal = std::array::from_fn(|i| (i * 73) as u8);
    for i in 0..=34 {
        bytes(w, &player_palette(&pal, color_pair(i, 34 - i)))?;
    }
    for i in 0..3 {
        let t = WorldTexture {
            width: 16,
            height: 8,
            pixels: (0..128)
                .map(|k| {
                    if i == 2 || i == 1 && k % 16 < 8 {
                        0
                    } else if k % 5 != 0 {
                        (k * 3) as u8
                    } else {
                        255
                    }
                })
                .collect(),
            ..WorldTexture::default()
        };
        let tones = sky_tones(&t, &pal);
        write!(w, "sky {}", u8::from(tones.clouds))?;
        floats(w, &[tones.cover])?;
        for x in tones
            .tone
            .into_iter()
            .chain(dyed(tones.tone, [0.3, 0.6, 0.9]))
        {
            write!(w, " {x}")?;
        }
        writeln!(w)?;
        let mut p = Picture {
            w: 24,
            h: 16,
            rgba: (0..1536).map(|j| (j * 39) as u8).collect(),
            packed: None,
        };
        cut_holes(&t, &mut p)?;
        bytes(w, &p.rgba)?;
        sky_alpha(&t, &mut p.rgba)?;
        bytes(w, &p.rgba)?;
    }
    bytes(w, &sky_noise())?;
    Ok(())
}

fn snapshot(w: &mut impl Write, s: &Scene) -> io::Result<()> {
    write!(w, "scene {} {} {:.9}", s.map, s.tracked, s.now)?;
    floats(w, &s.eye)?;
    floats(w, &s.angles)?;
    for b in &s.beam_ends {
        floats(w, b)?;
    }
    writeln!(w)?;
    for e in &s.entities {
        write!(
            w,
            "entity {} _{} {} {} {} {} {} {} {} {} {} {} {} {} {} {}",
            e.model,
            e.skin,
            e.frame,
            e.colors,
            e.number,
            e.effects,
            e.skinnum,
            e.holder,
            e.slot,
            e.tint,
            e.tint_mode,
            u8::from(e.shines),
            e.shell,
            e.outline,
            e.xray,
            flame_kind(e)
        )?;
        floats(w, &e.origin)?;
        floats(w, &e.angles)?;
        floats(w, &[e.alpha])?;
        writeln!(w)?;
    }
    for l in &s.lights {
        write!(w, "light {}", u8::from(l.extra))?;
        floats(w, &l.origin)?;
        floats(w, &l.color)?;
        floats(w, &[l.radius])?;
        writeln!(w)?;
    }
    Ok(())
}

fn games(w: &mut impl Write, world: &Collision, water: &Collision) -> io::Result<()> {
    let mut p = Parser {
        models: [
            "",
            "maps/box.bsp",
            "progs/player.mdl",
            "progs/eyes.mdl",
            "progs/v_shot.mdl",
            "progs/missile.mdl",
            "progs/grenade.mdl",
            "progs/spike.mdl",
            "progs/s_spike.mdl",
            "progs/gib1.mdl",
            "progs/backpack.mdl",
            "progs/g_rock.mdl",
            "progs/flame.mdl",
            "progs/flame2.mdl",
            "*1",
            "progs/armor.mdl",
            "progs/h_player.mdl",
        ]
        .map(|s| s.as_bytes().to_vec())
        .into(),
        player_model: 2,
        valid_sequence: 2,
        ..Parser::default()
    };
    for j in 0..7 {
        p.userinfo[j].id = 400 + j as i32;
        p.userinfo[j].info = format!(
            "\\name\\&cf0aABC !{j}\\skin\\My.Skin\\team\\{}\\topcolor\\{}\\bottomcolor\\ +9z{}",
            if j % 2 != 0 { "a" } else { "b" },
            j * 7,
            if j == 5 { "\\*spectator\\1" } else { "" }
        )
        .into_bytes();
        let a = &mut p.players[j];
        a.sequence = if j == 6 { 1 } else { 2 };
        a.model = if j == 4 { 3 } else { 2 };
        a.effects = ((j + 1) % 4 * 64) as u32;
        a.frame = if j == 3 { 55 } else { 3 };
        a.origin = [if j == 4 { 2. } else { (j * j * 17) as f32 }, 0., 25.];
        a.angles = [3.5 + j as f32, 11. * j as f32, 0.];
        a.weapon = (j % 3 + 1) as u8;
        p.player_stats[j][2] = 4;
        p.muzzle_flash[j] = 1.;
    }
    for j in 2..=17 {
        p.frames[2].entities.push(Entity {
            number: 40 + j,
            model: j as i32,
            frame: 49,
            skin: 3,
            colormap: 2,
            effects: if j % 2 != 0 { 4 } else { 8 },
            origin: [j as f32, 0., 24.],
            ..Entity::default()
        });
    }
    p.replacement.valid = true;
    p.replacement.entities.push(State {
        number: 100,
        model: 2,
        colormap: 3,
        frame: 60,
        effects: 128,
        ..State::default()
    });
    for j in 0..3 {
        p.statics.push(Entity {
            model: if j == 0 { 12 } else { 13 },
            frame: u16::from(j == 2),
            origin: [90. * j as f32, 0., 0.],
            ..Entity::default()
        });
    }
    for j in 0..36 {
        p.statics.push(Entity {
            model: 15,
            origin: [800. - 13. * j as f32, 0., 0.],
            ..Entity::default()
        });
    }
    p.beams[0] = Beam {
        entity: 1,
        kind: 1,
        start: [0., 0., 40.],
        end: [511., 0., 24.],
        end_time: 1.2,
    };
    p.beams[1] = Beam {
        entity: 2,
        kind: 2,
        start: [17., 0., 42.],
        end: [60., -70., 2.],
        end_time: 1.18,
    };
    p.beams[2] = Beam {
        entity: 80,
        kind: 3,
        start: [0., 0., 50.],
        end: [0., 0., -51.],
        end_time: 1.2,
    };
    p.beams[3] = Beam {
        entity: 0,
        kind: 2,
        start: [0.; 3],
        end: [0., 0., 5000.],
        end_time: 1.,
    };
    p.explosions[0] = ([40., 14., 9.], 0.75);
    p.explosions[1] = ([11., 3., 5.], 0.25);
    let mut m = Motion::default();
    let mut s = Scene::default();
    for i in 0..24 {
        p.now = 1. + 0.025 * f64::from(i);
        p.mvd = i % 4 == 2;
        p.serverinfo.insert(
            b"ktxmode".to_vec(),
            if i % 5 == 1 { b"race".to_vec() } else { vec![] },
        );
        p.players[1].origin[0] = 17. + i as f32;
        m.frame(&p, p.now, &View::default());
        let weapons = [
            if i % 7 != 0 {
                "progs/vwplayer.mdl"
            } else {
                "-"
            },
            "progs/w_axe.mdl",
            "progs/w_shot.mdl",
            "-",
        ]
        .map(Arc::from);
        let o = SceneOptions {
            tracked_body: i % 3 != 0,
            motion: (i % 4 != 0).then_some(&m),
            world: (i % 5 != 0).then_some(world),
            fake_shaft: (i % 3) as f32 * 0.5,
            muzzle_flash: i % 3,
            powerup_glow: (i + 1) % 3,
            explosion_light: (i % 4) as f32 * 0.4,
            vwep: if i % 6 != 0 { &weapons } else { &[] },
            explosion_sprite: i % 2 != 0,
            green_explosions: i % 3 == 2,
            muzzle_scale: 0.7,
            glow_scale: 0.6,
        };
        build_scene(
            &p,
            if i % 6 == 3 {
                NOBODY
            } else if i % 3 == 0 {
                5
            } else {
                0
            },
            &mut s,
            &o,
        );
        snapshot(w, &s)?;
        let mut f = ForcedLooks {
            team_colors: color_pair(22, 2),
            enemy_colors: color_pair(3, 17),
            team_tint: 456,
            enemy_tint: 987,
            tint_mode: 3,
            tint_mode_dead: 1,
            no_skins: i % 2 != 0,
            team_by_player: i % 4,
            enemy_by_player: (i + 1) % 4,
            team_power: ["quad", "", "both"].map(String::from),
            enemy_power: ["", "pent", ""].map(String::from),
            ..ForcedLooks::default()
        };
        if i % 5 == 0 {
            f.team_skin = "mine".into();
            f.enemy_skin = "theirs".into();
        }
        force_looks(&p, 0, &allowed_looks(f, i / 4 % 4 * 256), &mut s);
        outline_models(&p, 0, 12, 45, 89, i % 2 != 0, &mut s);
        let eye = s.eye;
        powerup_shells(&mut s);
        xray_players(&mut s, eye, if i % 2 != 0 { 90. } else { 0. });
        color_projectiles(
            &ProjectileColors {
                lightning: ProjectileColor {
                    color: 101,
                    shines: true,
                },
                rocket: ProjectileColor {
                    color: 202,
                    shines: false,
                },
                grenade: ProjectileColor {
                    color: 303,
                    shines: true,
                },
                spike: ProjectileColor {
                    color: 404,
                    shines: false,
                },
            },
            &mut s,
        );
        for h in shadows_of(&s, i % 3, eye) {
            write!(w, "shadow")?;
            floats(w, &h)?;
            writeln!(w)?;
        }
        if i % 2 != 0 {
            rockets_as_grenades(&mut s);
        }
        filter_scene(
            &SceneFilter {
                dead_bodies: i % 4,
                gibs: i & 1 != 0,
                backpacks: i & 2 != 0,
                flames: i & 4 != 0,
                nails: i & 8 != 0,
                rockets: i & 16 != 0,
            },
            &mut s,
        );
        leave_out_around(s.eye, &mut s);
        hide_tracked_eyes(&mut s);
        snapshot(w, &s)?;
    }
    let mut classic = Particles::default();
    let mut fx = Effects::default();
    let mut batch = Vec::new();
    for i in 0..36 {
        p.now = if i == 35 {
            0.4
        } else {
            1. + f64::from(i) * 0.06
        };
        let kind = [0, 1, 2, 3, 4, 7, 8, 10, 11, 12, 13, 3][i as usize % 12];
        p.add_effect(TempEvent {
            kind,
            count: 5,
            pos: [30., 40., 2.],
            time: p.now,
        });
        classic.explosions = i % 11;
        fx.explosions = i % 11;
        classic.teleports = i != 32;
        fx.teleports = i != 32;
        let style = if i / 12 % 2 == 0 {
            Style::New
        } else {
            Style::Fire
        };
        fx.blasts = style;
        fx.gates = style;
        fx.gore = style;
        fx.impacts = style;
        fx.bolts = style;
        fx.trails = style;
        fx.marks = i % 3 != 1;
        fx.bolt_glow = 0.7;
        fx.blood = 0.65;
        fx.alpha = 0.8;
        fx.blast_alpha = 0.56;
        fx.amount = if i % 2 != 0 { 1.4 } else { 0.7 };
        fx.size = 1.2;
        fx.time = 0.9;
        fx.blast_color = if i % 2 != 0 { 0x1290cf } else { -1 };
        fx.trail_color = if i % 3 != 0 { -1 } else { 0x445566 };
        fx.blood_color = 0x980024;
        classic.feed(&p, p.now);
        s.now = p.now;
        fx.feed(&p, Some(world), (i % 2 != 0).then_some(&s));
        fx.bolt(p.beams[0].end, Some(world), p.now);
        for j in 0..14 {
            let org = [
                (17 * i + if i == 16 { 250 } else { 0 }) as f32,
                (j * i) as f32,
                36.,
            ];
            let flags = trail_of(if j == 13 { 128 } else { 1 }, j);
            classic.trail(j as usize, flags, org, p.now);
            fx.trail(j as usize, flags, org, p.now);
        }
        fx.flames(&s, s.eye, p.now);
        fx.coronas(
            &[Lamp {
                pos: [34., 0., 12.],
                normal: [0., 1., 0.],
                size: 40.,
                rgb: 0x2356ab,
            }],
            s.eye,
            p.now,
            1.4,
        );
        fx.rain(
            world,
            &[[-2000., -2000., 400., 2000., -2000., 400., 0., 2000., 460.]],
            s.eye,
            p.now,
            0.15,
        );
        let cleared = fx.take(&mut batch, (i % 3 == 0).then_some(water));
        writeln!(
            w,
            "batch {i} {} {} {}",
            u8::from(cleared),
            classic.live().len(),
            batch.len()
        )?;
        for a in classic.live() {
            write!(w, "particle {} {} {:.9}", a.kind as i32, a.color, a.die)?;
            floats(w, &a.org)?;
            floats(w, &a.vel)?;
            floats(w, &[a.ramp])?;
            writeln!(w)?;
        }
        for a in &batch {
            write!(w, "fx")?;
            let raw = a.to_ne_bytes();
            for (k, &word) in raw.as_chunks::<4>().0.iter().enumerate() {
                if k != 12 && k != 13 {
                    floats(w, &[f32::from_ne_bytes(word)])?;
                }
            }
            write!(w, " ")?;
            bytes(w, &raw[48..56])?;
        }
    }
    Ok(())
}
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args_os().skip(1);
    let mut load = || -> Result<Collision, Box<dyn std::error::Error>> {
        Ok(Collision::load(&std::fs::read(
            args.next().ok_or("missing map")?,
        )?)?)
    };
    let world = load()?;
    let water = load()?;
    let mut w = io::BufWriter::new(io::stdout().lock());
    picture(&mut w)?;
    games(&mut w, &world, &water)?;
    w.flush()?;
    Ok(())
}

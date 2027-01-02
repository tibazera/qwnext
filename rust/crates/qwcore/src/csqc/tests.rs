use super::*;
use crate::proto::{
    protocol::{Extensions, FTE_CSQC, FTE_FLOAT_COORDS},
    svc::{GameStream, Parser, ServerData},
};

const HOST: &[u8] = include_bytes!("../../../../../tests/csqc/host.dat");

fn put(b: &mut [u8], at: usize, v: i32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes())
}

fn program(code: &[[u16; 4]], functions: &[(&str, i32)]) -> Vec<u8> {
    let mut b = vec![0; 60];
    put(&mut b, 0, 6);
    put(&mut b, 56, 4);
    put(&mut b, 8, 60);
    put(&mut b, 12, 1 + code.len() as i32);
    b.extend([0; 8]);
    for op in code {
        for x in op {
            b.extend(x.to_le_bytes())
        }
    }
    let start = b.len() as i32;
    put(&mut b, 32, start);
    put(&mut b, 36, 1 + functions.len() as i32);
    b.extend([0; 36]);
    let mut text = vec![0];
    for &(name, first) in functions {
        let mut f = [0; 36];
        put(&mut f, 0, first);
        put(&mut f, 16, text.len() as i32);
        b.extend(f);
        text.extend(name.as_bytes());
        text.push(0)
    }
    let start = b.len() as i32;
    put(&mut b, 40, start);
    put(&mut b, 44, text.len() as i32);
    b.extend(text);
    let start = b.len() as i32;
    put(&mut b, 48, start);
    put(&mut b, 52, 40);
    b.extend([0; 160]);
    b
}
#[test]
fn host_callbacks_and_fault_latch() -> Result<()> {
    let mut m = Module::new(HOST, 0)?;
    m.vm.builtin(3, |vm, ctx, _| {
        assert_eq!(vm.s(arg(1))?, b"progs/thing.mdl");
        *ctx.host += 1;
        Ok(())
    })?;
    assert!(m.start());
    assert_eq!(m.host, 2);
    assert_eq!(m.vm.ev(2, m.vm.field(b"origin"))?, [1., 2., 3.]);
    assert!(m.turned([0., 45., 0.]));
    assert!(!m.turned([0., 0., 0.]));
    assert_eq!(m.vm.globals_with_prefix(b"autocvar_").count(), 2);
    assert_eq!(m.vm.global_type(m.vm.global(b"input_angles")), b'v');
    assert!(!m.vm.world_writable);
    m.on_error = Some(|host, _| *host += 1);
    for _ in 0..2 {
        assert!(!m.run(m.vm.function(b"CSQC_UpdateView"), 3))
    }
    assert_eq!(m.host, 3);
    assert!(m.error().is_some_and(|e| e.0.contains("#300")));
    Ok(())
}
#[test]
fn bad_modules() {
    let file = program(&[[43, 0, 0, 0]], &[("main", 1)]);
    for n in 0..file.len() {
        assert!(Vm::<()>::new(&file[..n]).is_err())
    }
    let f = word(&file, 32) as usize + 36;
    for (at, v) in [
        (0, 7),
        (8, -1),
        (12, i32::MAX),
        (52, 27),
        (56, 0),
        (56, 65537),
        (f, 2),
        (f + 4, i32::MAX),
        (f + 8, -1),
        (f + 24, 9),
    ] {
        let mut b = file.clone();
        put(&mut b, at, v);
        assert!(Vm::<()>::new(&b).is_err())
    }
    for at in [16, 24] {
        let mut b = HOST.to_vec();
        let def = word(&b, at) as usize;
        put(&mut b, def, 0x7fff0003);
        put(&mut b, def + 4, 2);
        assert!(Vm::<()>::new(&b).is_err())
    }
}
#[test]
fn program_faults() -> Result<()> {
    for (op, reason) in [
        ([61, 0, 0, 0], "runaway loop"),
        ([61, 65534, 0, 0], "jump outside"),
        ([51, 4, 0, 0], "calls too deep"),
        ([43, 65535, 0, 0], "global out"),
        ([37, 4, 5, 0], "write to the world"),
        ([25, 5, 6, 7], "field out"),
        ([66, 0, 0, 0], "opcode"),
    ] {
        let mut v = Vm::new(&program(&[op], &[("main", 1)]))?;
        v.set_i(4, 1)?;
        v.set_i(6, i32::MAX)?;
        let result = v.call(&mut Context::new(&mut ()), 1, 0);
        assert!(result.is_err_and(|e| e.0.contains(reason) && e.0.ends_with("in main")));
    }
    Ok(())
}
#[test]
fn named_reentry_and_locals() -> Result<()> {
    let mut b = program(
        &[
            [51, 30, 0, 0],
            [43, 1, 0, 0],
            [6, 28, 29, 31],
            [43, 31, 0, 0],
        ],
        &[("main", 1), ("hook", 0), ("sum", 3)],
    );
    let f = word(&b, 32) as usize + 3 * 36;
    put(&mut b, f + 4, 28);
    put(&mut b, f + 8, 4);
    put(&mut b, f + 24, 2);
    put(&mut b, f + 28, 257);
    let mut v = Vm::<usize>::new(&b)?;
    v.named_builtin(b"hook", |v, ctx, _| {
        *ctx.host += 1;
        v.call(ctx, v.function(b"sum"), 2)
    })?;
    assert!(v.builtin(-1, |_, _, _| Ok(())).is_err());
    v.set_i(30, 2)?;
    v.set_f(28, 7.)?;
    v.set_f(arg(0), 2.)?;
    v.set_f(arg(1), 40.)?;
    let mut host = 0;
    let mut ctx = Context::new(&mut host);
    assert!(v.call(&mut ctx, 0, 0).is_err());
    assert!(v.call(&mut ctx, 1, 9).is_err());
    v.call(&mut ctx, 1, 0)?;
    assert_eq!(host, 1);
    assert_eq!(v.f(RETURN)?, 42.);
    assert_eq!(v.f(28)?, 7.);
    assert_eq!(v.budget, 9_999_996);
    Ok(())
}
#[test]
fn entities_and_string_roots() -> Result<()> {
    let mut v = Vm::new(&program(&[[43, 0, 0, 0]], &[("main", 1)]))?;
    for e in 1..MAX_EDICTS {
        assert_eq!(v.spawn()?, e as i32)
    }
    assert!(v.spawn().is_err());
    assert!(v.remove(0).is_err());
    v.set_ei(1, 2, 7)?;
    v.remove(1)?;
    v.remove(2)?;
    assert_eq!(v.spawn()?, 1);
    assert_eq!(v.ei(1, 2)?, 0);
    assert_eq!(v.ei(i32::MAX, -1)?, 0);
    assert!(v.set_ev(1, i32::MAX, [0.; 3]).is_err());
    assert_eq!(v.string(i32::MIN)?, b"");
    assert!(v.string(i32::MAX).is_err());
    v.set_s(28, vec![255])?;
    let h = v.new_string(b"field".to_vec())?;
    v.set_ei(1, 0, h)?;
    for _ in 0..4095 {
        v.new_string(vec![1])?;
    }
    v.call(&mut Context::new(&mut ()), 1, 0)?;
    assert_eq!(v.strings(), 2);
    assert_eq!(v.s(28)?, [255]);
    assert_eq!(v.string(h)?, b"field");
    assert_eq!(v.new_string(vec![0; MAX_BYTES - 6])?, -4097);
    assert!(v.new_string(vec![1]).is_err());
    Ok(())
}
#[test]
fn stream_and_rewind() -> std::result::Result<(), Box<dyn std::error::Error>> {
    let file = program(
        &[],
        &[("CSQC_Ent_Update", -360), ("CSQC_Parse_TempEntity", -364)],
    );
    let mut m = Module::new(&file, ())?;
    assert!(m.update_entity(7, &mut Reader::new(&[42]))?);
    assert_eq!(m.vm.f(RETURN)?, 42.);
    let e = m.entity_of(7);
    assert!(e > 0);
    m.remove_entity(7);
    assert!(!m.vm.alive(e));
    let mut short = Reader::new(&[1]);
    assert!(!m.temporary(&mut short)?);
    assert_eq!(short.position(), 0);
    assert!(m.event(&mut short).is_err());
    assert!(m.error().is_none());
    let mut parser = Parser {
        server: Some(ServerData {
            extensions: Extensions {
                fte: FTE_CSQC | FTE_FLOAT_COORDS,
                ..Default::default()
            },
            servercount: 1,
            gamedir: vec![],
            player: 0,
            spectator: false,
            level: vec![],
            movevars: [0.; 10],
        }),
        game: Some(Box::new(m)),
        ..Default::default()
    };
    let mut packet = Reader::new(&[83, 0, 0, 128, 63, 1]);
    parser.parse(&mut packet, |_| {})?;
    assert!(packet.eof());
    Ok(())
}
#[test]
fn byte_strings_and_formatting() -> Result<()> {
    let mut vm = Vm::new(&program(
        &[],
        &[
            ("tokenize", -441),
            ("argv", -442),
            ("fmt", -627),
            ("stof", -81),
        ],
    ))?;
    vm.add_pure_builtins();
    let mut host = ();
    let mut ctx = Context::new(&mut host);
    vm.set_s(4, b"// ignore\n a, 'b''c'".to_vec())?;
    vm.call(&mut ctx, 1, 1)?;
    assert_eq!(vm.f(1)?, 3.);
    vm.set_f(4, -1.)?;
    vm.call(&mut ctx, 2, 1)?;
    assert_eq!(vm.s(1)?, b"b'c");
    vm.set_s(4, b"%#06x %.2e %v %i %.2s".to_vec())?;
    vm.set_f(7, 42.)?;
    vm.set_f(10, 0.125)?;
    vm.set_v(13, [0., 1., -2.])?;
    vm.set_i(16, -7)?;
    vm.set_s(19, vec![255, 1, 2])?;
    vm.call(&mut ctx, 3, 6)?;
    assert_eq!(vm.s(1)?, b"0x002a 1.25e-01 0 1 -2 -7 \xff\x01");
    vm.set_s(4, b" -0x1.8p2junk".to_vec())?;
    vm.call(&mut ctx, 4, 1)?;
    assert_eq!(vm.f(1)?, -6.);
    Ok(())
}

#[test]
fn exact_depth_and_world_writes() -> Result<()> {
    let file = program(
        &[
            [8, 28, 29, 28],
            [50, 28, 2, 0],
            [51, 30, 0, 0],
            [43, 28, 0, 0],
            [30, 5, 6, 31],
            [37, 4, 31, 0],
            [43, 4, 0, 0],
        ],
        &[("down", 1), ("poke", 5)],
    );
    let mut v = Vm::new(&file)?;
    let mut host = ();
    let mut ctx = Context::new(&mut host);
    v.set_f(29, 1.)?;
    v.set_i(30, 1)?;
    v.set_f(28, 64.)?;
    v.call(&mut ctx, 1, 0)?;
    assert_eq!(v.f(RETURN)?, 0.);
    v.set_f(28, 65.)?;
    assert!(v.call(&mut ctx, 1, 0).is_err());
    v.set_i(4, 42)?;
    assert!(v.call(&mut ctx, 2, 1).is_err());
    v.world_writable = true;
    v.call(&mut ctx, 2, 1)?;
    assert_eq!(v.ei(0, 0)?, 42);
    Ok(())
}

fn client(file: &[u8]) -> Result<crate::client::csqc::CsqcHost> {
    use crate::client::csqc::{CsqcHost, Host};
    let mut p = Box::<Parser>::default();
    p.models = vec![vec![], b"maps/x.bsp".to_vec(), b"progs/thing.mdl".to_vec()];
    CsqcHost::load(
        file,
        Host::new(
            p,
            crate::fs::Vfs::new(".", "qw"),
            None,
            Box::new(|_| String::new()),
        ),
    )
}
fn draw(module: &mut crate::client::csqc::CsqcHost) -> &crate::client::csqc::View {
    use crate::client::{motion::Motion, prediction::PendingMoves};
    module.frame(
        Default::default(),
        &Motion::default(),
        &PendingMoves {
            sequence: 1,
            ms: 0.,
            msec: 13,
            held: Default::default(),
            cmds: vec![],
        },
    )
}
#[test]
fn remote_faults_stop_only_the_client_module() -> Result<()> {
    for (op, operand, reason) in [
        ([61, 0, 0, 0], 0, "runaway loop"),
        ([51, 28, 0, 0], 1, "calls too deep"),
        ([37, 4, 28, 0], -1, "write outside"),
        ([51, 28, 0, 0], 2, "string out of range"),
    ] {
        let mut m = client(&program(&[op], &[("CSQC_UpdateView", 1), ("sound", -177)]))?;
        m.vm.set_i(28, operand)?;
        // UpdateView supplies width in parm0. Its raw float bits are not a string.
        if operand == 2 {
            m.vm.set_i(29, i32::MAX)?;
            let file = program(
                &[[31, 29, 4, 0], op],
                &[("CSQC_UpdateView", 1), ("sound", -177)],
            );
            m = client(&file)?;
            m.vm.set_i(28, 2)?;
            m.vm.set_i(29, i32::MAX)?;
        }
        assert!(!draw(&mut m).drawn);
        assert!(
            m.error().is_some_and(|e| e.0.contains(reason)),
            "{:?}",
            m.error()
        );
        assert!(!m.run(1, 0));
        assert!(m.host.sounds.is_empty());
    }
    let mut m = client(&program(&[], &[("CSQC_Parse_Event", -115)]))?;
    let h = m.vm.new_string(vec![b'x'; (MAX_BYTES / 8) + 1])?;
    for k in 0..8 {
        m.vm.set_i(arg(k), h)?
    }
    assert!(!m.run(1, 8));
    assert!(m.error().is_some_and(|e| e.0.contains("string memory")));
    // A number of its own that is none does not stop it, as in C++.
    let mut odd = client(&program(
        &[[1, 28, 28, 29], [43, 0, 0, 0]],
        &[("CSQC_UpdateView", 1)],
    ))?;
    odd.vm.set_f(28, f32::MAX)?;
    draw(&mut odd);
    assert!(odd.error().is_none());
    assert!(odd.vm.f(29)?.is_infinite());
    let mut good = client(HOST)?;
    assert!(draw(&mut good).drawn);
    Ok(())
}

#[test]
fn recursive_predraw_has_a_limit() -> Result<()> {
    let mut m = client(HOST)?;
    let f = m.vm.function(b"addentities");
    assert_ne!(f, 0);
    m.vm.set_ei(1, m.vm.field(b"predraw"), f)?;
    assert!(!draw(&mut m).drawn);
    assert!(m.error().is_some_and(|e| e.0.contains("calls too deep")));
    Ok(())
}

#[test]
fn screen_data_has_quake_bytes_and_no_graphics_dependency() -> Result<()> {
    use crate::client::csqc::Ink;
    let file = program(
        &[
            [31, 30, 7, 0],
            [32, 31, 10, 0],
            [57, 28, 0, 0],
            [57, 29, 0, 0],
            [43, 0, 0, 0],
        ],
        &[("CSQC_UpdateView", 1), ("text", -455), ("picture", -456)],
    );
    let mut m = client(&file)?;
    m.vm.set_i(28, 2)?;
    m.vm.set_i(29, 3)?;
    m.vm.set_s(30, vec![255, 65])?;
    m.vm.set_v(31, [8., 9., 0.])?; // the third argument, which the call itself uses
    m.vm.set_v(arg(3), [1., 0., 1.])?;
    m.vm.set_f(arg(4), 0.5)?;
    let v = draw(&mut m);
    assert_eq!(v.screen.len(), 2);
    assert!(matches!(&v.screen[0].ink,Ink::Text(s) if s==&[255,65]));
    assert!(matches!(&v.screen[1].ink,Ink::Picture(s) if s==&[255,65]));
    assert_eq!(v.screen[1].size, [8., 9., 0.]);
    assert_eq!(v.screen[1].alpha, 0.5);
    Ok(())
}

fn live_parser() -> Box<Parser> {
    let mut p = Box::<Parser>::default();
    p.server = Some(ServerData {
        extensions: Extensions {
            fte: FTE_CSQC,
            ..Default::default()
        },
        player: 0,
        spectator: false,
        level: vec![],
        gamedir: vec![],
        servercount: 1,
        movevars: [0.; 10],
    });
    p
}
#[test]
fn live_entity_boundaries_and_fault_recovery() -> std::result::Result<(), Box<dyn std::error::Error>>
{
    use crate::client::csqc::{Live, Signon};
    let mut p = live_parser();
    let file = program(
        &[[61, 0, 0, 0]],
        &[("CSQC_Ent_Update", -360), ("CSQC_Parse_Event", 1)],
    );
    p.game = Some(Box::new(Live::Module(Box::new(client(&file)?))));
    p.parse(&mut Reader::new(&[76, 7, 0, 42, 0, 0, 3, 0, 100]), |_| {})?;
    assert_eq!(p.stats[0], 100);
    let state = |p: &mut Parser| {
        Live::with(p, |g| {
            if let Live::Module(m) = g {
                Some((m.entity_of(7), m.vm.f(RETURN).ok()))
            } else {
                None
            }
        })
        .flatten()
    };
    assert_eq!(state(&mut p), Some((1, Some(42.))));
    p.parse(&mut Reader::new(&[92, 7, 0, 2, 0, 99, 255, 0, 0]), |_| {})?;
    assert_eq!(state(&mut p), Some((1, Some(99.))));
    p.parse(&mut Reader::new(&[76, 7, 128, 0, 0]), |_| {})?;
    assert_eq!(state(&mut p), Some((0, Some(99.))));
    p.parse(
        &mut Reader::new(&[90, 4, 0, 0, 0, 192, 127, 3, 0, 53]),
        |_| {},
    )?;
    assert_eq!(p.stats[0], 53);
    let mut signon = Signon::default();
    assert_eq!(signon.response(&mut p), Some("disablecsqc"));
    assert!(signon.error.is_some_and(|e| e.0.contains("runaway loop")));
    assert!(p.game.is_none());
    p.parse(&mut Reader::new(&[76, 7, 0, 3, 0, 99]), |_| {})?;
    assert_eq!(p.stats[0], 53);
    p.parse(&mut Reader::new(&[3, 0, 72]), |_| {})?;
    assert_eq!(p.stats[0], 72);
    Ok(())
}

#[test]
fn verified_signon_download_and_unload() -> std::result::Result<(), Box<dyn std::error::Error>> {
    use crate::{
        client::csqc::{Live, Offer, Signon},
        fs::Vfs,
        proto::{checksum::block_checksum, svc::Download},
    };
    let mut p = live_parser();
    let mut s = Signon::default();
    let resolve = |s: &mut Signon, p: &mut Parser| {
        s.resolve(p, Vfs::new(".", "qw"), Box::new(|_| String::new()))
    };
    let sum = block_checksum(HOST);
    for (key, value) in [
        ("*csprogs", format!("0x{sum:x}")),
        ("*csprogssize", HOST.len().to_string()),
        ("*csprogsname", "../bad.dat".to_owned()),
    ] {
        p.serverinfo
            .insert(key.as_bytes().to_vec(), value.into_bytes());
    }
    let offer = Offer::read(&p).ok_or("missing offer")?;
    assert_eq!(offer.remote(), "csprogs.dat");
    assert!(offer.matches(HOST));
    assert!(!offer.matches(&HOST[..HOST.len() - 1]));
    let transfer = |s: &mut Signon, data: Vec<u8>| {
        s.transfer.on_message(
            &Download::Classic {
                size: data.len() as i16,
                percent: 100,
                data,
            },
            None,
            "",
        )
    };
    assert_eq!(
        resolve(&mut s, &mut p).as_deref(),
        Some("download csprogs.dat")
    );
    assert!(transfer(&mut s, vec![0; HOST.len()]).is_err());
    assert_eq!(resolve(&mut s, &mut p).as_deref(), Some("disablecsqc"));
    assert_eq!(resolve(&mut s, &mut p), None);
    s.unload(&mut p);
    resolve(&mut s, &mut p);
    s.progress(5.);
    assert_eq!(s.timeout(25.), None);
    assert_eq!(s.timeout(25.1), Some("disablecsqc"));
    s.unload(&mut p);
    resolve(&mut s, &mut p);
    transfer(&mut s, HOST.to_vec())?;
    assert_eq!(
        s.transfer.complete().map(|(name, _)| name),
        Some(offer.path().as_str())
    );
    assert_eq!(resolve(&mut s, &mut p).as_deref(), Some("enablecsqc"));
    assert!(Live::with(&mut p, |g| g.packet(1, 1.)).is_some());
    p.parse(&mut Reader::new(&[2]), |_| {})?;
    assert!(p.game.is_none());
    Ok(())
}

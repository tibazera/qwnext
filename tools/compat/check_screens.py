#!/usr/bin/env python3
"""Every row of the settings, as the C++ client and the Rust one make it: text, buttons, order and the line of each button.

Needs a graphics card for the C++ side (its pages do not open without one): a software one, as in CI, will do."""
import argparse, pathlib, random, re, subprocess, sys, tempfile

SECTIONS = ["cfgs", "jogador", "controles", "mira", "time", "video", "mundo", "arsenal", "efeitos", "hud", "placar", "chat", "assistir",
            "som", "predicao", "interface"]
QUERIES = ["rocket", "color", "+jump", "volume", "nothing like this", "red", "menu", "cor", "video", "weapon 7 3", "quality", "a"]


def main():
    sys.stdout.reconfigure(errors="replace")
    a = argparse.ArgumentParser(description=__doc__)
    a.add_argument("--reference", required=True)
    a.add_argument("--candidate", required=True)
    a.add_argument("--ui", type=pathlib.Path, default=pathlib.Path(__file__).resolve().parents[2] / "ui")
    a.add_argument("--rounds", type=int, default=40, help="random settings, each on every section")
    a.add_argument("--seed", type=int, default=1)
    a = a.parse_args()
    random.seed(a.seed)
    # What to set: the lines of the buttons themselves, as the first run gives them, and a few values no button has.
    odd = ["v_kicktime 0", "r_viewmodeloffset \"1.5 -3 70\"", "menu_color \"12 34 56\"", "crosshaircolor 9 8 7", "r_watercolor 1 2 3", "bind x \"say hi; +jump\"",
           "bind f1 impulse 7", "alias go \"weapon 7 3\"", "bind g go", "bind h tp_msgcoming", "bind z +jump", "bind k \"say <b>{{x}} & co\"", "name \"<i>{{n}} & me\"", "team r&d",
           "menu_textsize 93", "sensitivity 3.14159", "m_yaw 0.0333", "gamma 0.77", "gl_consolefont povo", "skin rare", "teamskin blue", "weapon_skin rl iron",
           "weapon_skin axe bone", "hud_style placas", "hud_style league", "hud_ready corners", "gfx_preset alto", "volume 0.0321", "fov 117", "renderscale 63",
           "cl_maxfps 500", "scr_consize 0.37", "crosshairvec_gap 0.333", "r_floorcolor \"1 2 3\"", "cl_bob 0.013", "r_wateralpha 0.03", "setinfo w_switch 2",
           "setinfo b_switch 2", "bind_broadcast q \"track next\"", "r_texturepack_dm3 rock", "r_texturepack_all off"]
    with tempfile.TemporaryDirectory() as temp:
        file = pathlib.Path(temp) / "cases"

        def run(tool, cases):
            file.write_bytes(b"".join(f"case {tab} {kit} {query}\n{text}end\n".encode() for tab, kit, query, text in cases))
            r = subprocess.run([pathlib.Path(tool).resolve(), a.ui.resolve(), file], capture_output=True)
            if r.returncode:
                sys.exit(f"{tool}: {r.stderr[-800:].decode(errors='replace')}")
            return r.stdout.decode("utf8", "replace").replace("\r", "").split("== ")[1:]

        plain = [(tab, kit, "", text) for kit in ("none", "full") for text in ("", "language pt-BR\n") for tab in SECTIONS]
        first = run(a.candidate, plain[:32])
        lines = {part.strip() for page in first for l in page.splitlines()[1:] if l.startswith("  ") for part in re.sub(r"^  (dec|inc) ", "", l).split(";")}
        lines = sorted(l for l in lines if " " in l and l.split()[0] not in ("capture", "capture_broadcast", "edit", "unbind", "language", "map", "texturepack", "cfg_reset"))
        cases = plain + [("video", kit, q, text) for kit in ("none", "full") for q in QUERIES for text in ("", "language pt-BR\n")]
        for i in range(a.rounds):
            text = "\n".join(random.sample(lines, 120) + random.sample(odd, 12)) + "\n" + random.choice(["", "language pt-BR\n", "crosshairvec 1\n"])
            cases += [(tab, random.choice(["none", "full"]), "", text) for tab in SECTIONS] + [("video", "full", random.choice(QUERIES), text)]
        want, got = run(a.reference, cases), run(a.candidate, cases)
    bad = [(c, w, g) for c, w, g in zip(cases, want, got) if w != g]
    rows = sum(p.count("cfg-row") for p in want)
    if len(want) != len(cases) or len(got) != len(cases) or bad:
        for case, w, g in bad[:4]:
            print("differs:", case[:3])
            w, g = w.splitlines(), g.splitlines()
            shown = 0
            for i in range(max(len(w), len(g))):
                x, y = (w[i] if i < len(w) else "(none)"), (g[i] if i < len(g) else "(none)")
                if x != y:
                    k = next((k for k, (p, q) in enumerate(zip(x, y)) if p != q), min(len(x), len(y)))
                    print(f"  line {i} at {k}\n    C++  ...{x[max(0, k - 80):k + 120]}\n    Rust ...{y[max(0, k - 80):k + 120]}")
                    shown += 1
                    if shown == 2: break
        sys.exit(f"{len(bad)} of {len(cases)} pages differ")
    print(f"{len(cases)} pages, {rows} rows: the same")


if __name__ == "__main__":
    main()

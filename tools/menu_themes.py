"""Makes the other looks of the menu from the League one: python tools/menu_themes.py
Source: ui/themes/qwleague/{menu,home}.rml. Written: cinematica, esports, industrial (ui/themes) and classico (ui/rml).
Each one is the same documents with its own color, letters and place for things, so a change to a page is made once, there.
Change the source or the table below, never the files written."""
import colorsys
import pathlib
import re

UI = pathlib.Path(__file__).resolve().parent.parent / "ui"
KEEP = {"ff3050", "34d977", "f5b400", "b06bff", "c79bff", "f7d98a", "ffd3d9"}  # loss, win, warning...: they mean the same everywhere
BG = '<div id="bg" class="layer"></div>\n<div id="shade" class="layer"></div>'
TABS = {"home": "Home", "servers": "Play", "demos": "Demos", "jump": "Speed Jump", "cast": "Broadcast", "league": "QWLeague", "settings": "Settings"}


def tab(page):
    extra = ' class="play"' if page == "servers" else ' class="league" data-if="lg_tab"' if page == "league" else ""
    return f"""<tab{extra} data-class-active="page == '{page}'" data-event-click="page = '{page}'">{TABS[page]}</tab>"""


SIDE = '<nav>\n  ' + "\n  ".join(tab(p) for p in ("servers", "home", "demos", "jump", "cast", "league", "settings")) + \
       '\n  <tab id="quit" class="danger" data-event-click="action(\'quit\')">{{ quit_text }}</tab>\n</nav>'

THEMES = {
    # hue and saturation of the accent, hue of the greys and how much of it, color of the words on the accent, letters
    "cinematica": dict(hue=30, sat=1.0, grey=(24, 0.16), on="#180a00", font="Oxanium", ground=BG, nav=SIDE, about="a wall of our corridor out of focus, large navigation down the left side, amber", menu="""
#bg { decorator: image(bg.jpg cover); }
#shade { decorator: linear-gradient(to right, #050608f4 0%, #050608b8 32%, #05060850 62%, #05060890 100%); }
#glow { top: 0; bottom: 0; height: auto; decorator: radial-gradient(circle at 56% 42%, #ff7a1a38 0%, #ff7a1a00 42%); }
#top { display: none; }
#brand { left: 52dp; top: 26dp; width: 250dp; height: 76dp; }
nav { left: 40dp; right: auto; top: 128dp; width: 276dp; height: auto; display: block; }
tab { height: 52dp; line-height: 52dp; margin: 0 0 4dp; padding: 0 20dp; font-size: 23dp; border-bottom-width: 0; border-left: 4dp #ff3b1f00;
      transition: padding-left background-color color 0.15s cubic-out; }
tab:hover { padding-left: 30dp; }
tab.active { border-left-color: #ff3b1f; decorator: linear-gradient(to right, #ff3b1f50 0%, #ff3b1f00 90%); background-color: #00000000; }
tab.play { width: auto; height: 84dp; line-height: 82dp; margin: 0 0 18dp; padding: 0; font-size: 40dp; border: 1dp #ffb08a80; border-radius: 4dp; transform-origin: 0% 50%; transition: transform 0.12s cubic-out; }
tab.play:hover { padding-left: 0; }
tab.danger { margin: 18dp 0 0; }
#page { left: 352dp; right: 40dp; top: 40dp; bottom: 48dp; }
.ticker { background-color: #00000000; }
@media (max-width: 1500dp) {
  #brand { left: 24dp; top: 18dp; width: 190dp; height: 58dp; }
  nav { left: 20dp; top: 92dp; width: 200dp; }
  tab { height: 42dp; line-height: 42dp; font-size: 17dp; padding: 0 14dp; }
  tab.play { height: 64dp; line-height: 62dp; font-size: 29dp; margin: 0 0 12dp; }
  #page { left: 240dp; right: 20dp; top: 24dp; }
}
@media (max-width: 1100dp) {
  #brand { display: block; left: 12dp; width: 130dp; height: 40dp; }
  nav { left: 10dp; top: 70dp; width: 140dp; }
  tab { font-size: 14dp; padding: 0 8dp; height: 36dp; line-height: 36dp; }
  tab.play { font-size: 22dp; height: 50dp; line-height: 48dp; }
  #page { left: 162dp; right: 12dp; }
}""", home="""
#sv.hm .local { flex: 0 0 31%; }
#sv.hm .local .sv-hint { font-size: 13dp; }
#sv.hm .local .sv-filters chip { padding: 0 9dp; margin-right: 4dp; }
@media (max-width: 1500dp) { #sv.hm .local { flex: 0 0 34%; } #sv.hm .local .sv-hint { font-size: 12dp; } #sv.hm .local .sv-tools #open { flex: 0 0 76dp; width: 76dp; } }"""),
    "esports": dict(hue=187, sat=1.0, grey=(208, 0.42), on="#041018", font="Oxanium", ground=BG, nav=None, about="an arena in neon: slanted plates, cyan, with magenta in the far corner; the player's card on the left and the maps on the right", menu="""
#bg { decorator: image(bg.jpg cover); }
#shade { decorator: radial-gradient(circle at 100% 100%, #a5006360 0%, #a5006300 48%); }
#glow { height: 240dp; }
#floor { decorator: linear-gradient(to bottom, #04060cb0 0%, #04060c60 40%, #04060cf0 100%); }
tab { transform: skewX(-12deg); margin-right: 4dp; font-size: 16dp; }
tab.active { background-color: #ff3b1f; color: #ffffff; }
tab.play { margin: 0 28dp; border-radius: 0; border-width: 0 6dp 0 0; border-color: #ff2fa0; decorator: none; background-color: #ff3b1f; transform: skewX(-12deg); }  /* flat: a gradient would not lean with the plate */
tab.play.active { border-color: #ff2fa0; }
tab.play:hover { decorator: none; background-color: #ff6a40; border-color: #ff2fa0; transform: skewX(-12deg) scale(1.05); }
button.primary { border-radius: 0; border-right: 4dp #ff2fa0; }
chip.on, #page .sv-filters chip.on { border-right: 3dp #ff2fa0; }
@media (max-width: 1500dp) { tab { font-size: 14dp; } tab.play { margin: 0 20dp; } }
@media (max-width: 1100dp) { tab { font-size: 12dp; margin-right: 2dp; } tab.play { margin: 0 10dp; } }""", home="""
#hmpage #sv.hm .sv-main { flex-direction: row-reverse; }
#sv.hm .profile { border-left-width: 0; border-right: 1dp #2a2a33; }
#sv.hm card.tile { border-right: 3dp #2a2a33; transform-origin: 100% 50%; }
#sv.hm card.tile:hover { border-right-color: #ff2fa0; }"""),
    "industrial": dict(hue=20, sat=0.72, grey=(26, 0.2), on="#ffffff", font=None, ground=BG, nav=None, about="iron plates: the navigation is a heavy bar at the bottom, the logo stands over the middle, rust and bronze", menu="""
#bg { decorator: image(bg.jpg cover); }
#shade { background-color: #0c0a08d8; }
#glow { top: auto; bottom: 0; height: 260dp; decorator: radial-gradient(ellipse at 50% 100%, #ff3b1f60 0%, #ff3b1f20 22%, #ff3b1f00 46%); }
#top { top: auto; bottom: 0; height: 68dp; border-top: 2dp #3a3a45; decorator: linear-gradient(to bottom, #262630 0%, #14141a 100%); }
#brand { left: 50%; margin-left: -120dp; top: 8dp; width: 240dp; height: 66dp; }
nav { top: auto; bottom: 0; height: 92dp; align-items: flex-end; }
.nl, .nr { height: 66dp; }
tab { height: 64dp; line-height: 64dp; margin-right: 3dp; border-bottom: 0dp #00000000; border-top: 2dp #3a3a45; decorator: linear-gradient(to bottom, #2a2a33 0%, #1a1b20 100%); }
tab:hover { decorator: linear-gradient(to bottom, #3a3a45 0%, #262630 100%); }
tab.active { border-top-color: #ff3b1f; decorator: linear-gradient(to bottom, #ff3b1f70 0%, #4a150d 100%); }
tab.play { height: 88dp; line-height: 86dp; margin: 0 14dp; border: 2dp #ffb08a80; border-bottom-width: 0; border-radius: 0; transform-origin: 50% 100%; }
tab.danger { margin-right: 0; }
button, chip, card, #page .sv-tools button, #page .sv-filters chip, #page #field, #page #sv-search, #page .sv-list, #page .sv-side, #page .cfg-nav, #page #cfg #opts { border-radius: 0; }
button { border-top-color: #585862; }
#page { top: 84dp; bottom: 112dp; }
.ticker { top: 24dp; bottom: auto; background-color: #00000000; }
#up-version { top: 34dp; bottom: auto; }
@media (max-width: 1500dp) { #brand { margin-left: -90dp; width: 180dp; height: 50dp; } #page { top: 66dp; } .ticker { top: 12dp; } #up-version { top: 20dp; } }
@media (max-width: 1100dp) { #brand { display: block; left: 50%; margin-left: -70dp; width: 140dp; height: 42dp; top: 8dp; } tab { margin-right: 1dp; } }""", home="""
#sv.hm card.tile, #sv.hm shot, #sv.hm shot img, #sv.hm .hm-demos demo { border-radius: 0; }
#sv.hm .profile { border: 1dp #3a3a45; border-top: 3dp #ff3b1f; }"""),
    "classico": dict(hue=200, sat=0.86, grey=(214, 0.22), on="#041018", font=None, ground="", nav=None, about="the game shows through: no picture behind, thin blue lines", menu="""
body { background-color: #05080cc8; }
#top { border-bottom: 1dp #ff3b1f; }
#floor { decorator: linear-gradient(to bottom, #08080a00 0%, #08080a00 62%, #060607a0 100%); }""", home=""),
}


def recolor(text, t):
    def one(m):
        rgb, alpha = m[1].lower(), m[2] or ""
        if rgb in KEEP:
            return m[0]
        h, l, s = colorsys.rgb_to_hls(*(int(rgb[i:i + 2], 16) / 255 for i in (0, 2, 4)))
        if s > 0.4 and (h * 360 < 30 or h * 360 > 350) and 0.05 < l < 0.97:
            h, s = (t["hue"] + (h * 360 - 8) * 0.5) / 360, s * t["sat"]
        elif l < 0.45:
            h, s = t["grey"][0] / 360, t["grey"][1]
        else:
            return m[0]
        return "#" + "".join(f"{round(c * 255):02x}" for c in colorsys.hls_to_rgb(h % 1, l, s)) + alpha
    return re.sub(r"#([0-9a-fA-F]{6})([0-9a-fA-F]{2})?\b", one, text)


def readable(text, on):
    """Words on a surface of the accent take the color that can be read there; dark ones need its gradients light from the top."""
    if on != "#ffffff":
        text = text.replace("#7a1c0e 0%, #b32814 45%", "#e0371b 0%, #ff3b1f 45%").replace("#a32411 0%, #e0371b 45%", "#ff4a26 0%, #ff5a3c 45%").replace("#b32814 0%", "#e0371b 0%").replace("#e0371b 0%, #ff6a40 100%", "#ff4a26 0%, #ff6a40 100%")
    def rule(m):
        names, body = m[1], m[2]
        if re.search(r"background-color: #(ff3b1f|ff5a3c|c92a14);", body) or "#hm-version.new" in names:
            body = re.sub(r"(?<![-\w])color: #ffffff", "color: " + on, body)
        return names + "{" + body + "}"
    return re.sub(r"([^{}]*)\{([^{}]*)\}", rule, text)


def letters(text, font):
    if not font:
        return text
    text = text.replace('"Saira Condensed"', font).replace("font-weight: 900", "font-weight: bold")  # a wider face: the large sizes shrink
    return re.sub(r"font-size: (\d+)dp", lambda m: f"font-size: {round(int(m[1]) * 0.78)}dp" if int(m[1]) > 15 else m[0], text)


def made(name, t):
    league = UI / "themes" / "qwleague"
    for part in ("menu", "home"):
        text = (league / f"{part}.rml").read_text(encoding="utf-8")
        head, style, rest = re.split(r"(?<=<style>\n)|(?=</style>)", text)
        style = re.sub(r"/\* (Theme|Home) .*?\*/", lambda m: f"/* {'Menu' if part == 'menu' else 'Home'} of the \"{name}\" theme: {t['about']}.\n   Written by tools/menu_themes.py from the League one: change it there. */", style, count=1, flags=re.S)
        if part == "menu":
            style = re.sub(r"@spritesheet ground .*?\n|#ground.*?\n", "", style)
            rest = re.sub(r'<div id="ground".*?\n', t["ground"] + "\n" if t["ground"] else "", rest)
            if t["nav"]:
                rest = re.sub(r"<nav>.*?</nav>", lambda m: t["nav"], rest, flags=re.S)
        own = t[part].replace("\n", "\n").strip()
        text = head + recolor(readable(letters(style, t["font"]) + (own + "\n" if own else ""), t["on"]), {**t}) + rest
        to = UI / "rml" if name == "classico" else UI / "themes" / name
        if name == "classico":
            text = text.replace("../../rml/", "").replace("../../", "../")
        (to / f"{part}.rml").write_text(text, encoding="utf-8", newline="\r\n")
        assert text.count("{{") == text.count("}}") and "ground" not in re.sub("background", "", style)


for name, theme in THEMES.items():
    made(name, theme)
    print(name)

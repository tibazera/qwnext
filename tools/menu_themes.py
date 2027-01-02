"""Makes the other looks of the menu from the League one: python tools/menu_themes.py
Source: ui/themes/qwleague/{menu,home}.rml. Written: cinematica, esports, industrial (ui/themes) and classico (ui/rml).
Each one is the same documents with its own letters and place for things, so a change to a page is made once, there.
Industrial and Classic have a menu and a Home of their own shape, made of the same pieces.
Change the source or the table below, never the files written."""
import colorsys
import pathlib
import re

UI = pathlib.Path(__file__).resolve().parent.parent / "ui"
BG = '<div id="bg" class="layer"></div>\n<div id="shade" class="layer"></div>'
TABS = {"home": "Home", "servers": "Play", "demos": "Demos", "jump": "Speed Jump", "cast": "Broadcast", "league": "QWLeague", "settings": "Settings"}


def tab(page):
    extra = ' class="play"' if page == "servers" else ' class="league" data-if="lg_tab"' if page == "league" else ""
    return f"""<tab{extra} data-class-active="page == '{page}'" data-event-click="page = '{page}'">{TABS[page]}</tab>"""


SIDE = '<nav>\n  ' + "\n  ".join(tab(p) for p in ("servers", "home", "demos", "jump", "cast", "league", "settings")) + \
       '\n  <tab id="quit" class="danger" data-event-click="action(\'quit\')">{{ quit_text }}</tab>\n</nav>'

ICONS = {"home": "person", "servers": "play", "demos": "film", "jump": "down", "cast": "eye", "league": "people", "settings": "gear"}
RAIL = '<div id="rail"></div>\n<nav>\n  ' + "\n  ".join(tab(p).replace(TABS[p] + "</tab>", f'<icon class="i-{ICONS[p]}"></icon>{TABS[p]}</tab>') for p in ("servers", "home", "demos", "jump", "cast", "league", "settings")) + \
       '\n  <tab id="quit" class="danger" data-event-click="action(\'quit\')">{{ quit_text }}</tab>\n</nav>'


def word(page, name, cls="", event=""):
    given = f' class="{cls}"' if cls else ""
    return f"""<tab{given} {event or f"data-class-active=\"page == '{page}'\" data-event-click=\"page = '{page}'\""}><i></i>{name}</tab>"""


WORDS = '<div id="plaque" data-if="page == \'home\' &amp;&amp; !local"><i></i></div>\n<nav data-class-main="page == \'home\' &amp;&amp; !local">\n  ' + "\n  ".join((
    word("", "Main menu", "sub", "data-event-click=\"page = 'home'; local = false\""),
    word("", "Back to the game", "only", "data-if=\"can_resume\" data-event-click=\"action('resume')\""),
    word("servers", "Play", "play"),
    word("", "Local game", "", "data-class-active=\"page == 'home' &amp;&amp; local\" data-event-click=\"page = 'home'; local = true\""),
    word("demos", "Demos"), word("jump", "Speed Jump"), word("cast", "Broadcast"),
    word("league", "QWLeague").replace("<tab", '<tab data-if="lg_tab"', 1), word("settings", "Settings"))) + \
    '\n  <tab id="quit" class="danger only" data-event-click="action(\'quit\')"><i></i>{{ quit_text }}</tab>\n</nav>'

THEMES = {
    # hue of the greys and how much of it, letters. The accent is the same in all: the blue of our logo, or the color the player wants
    "cinematica": dict(grey=(218, 0.14), font="Oxanium", ground=BG, nav=SIDE, about="a wall of our corridor out of focus, large navigation down the left side", menu="""
#bg { decorator: image(bg.jpg cover); }
#shade { decorator: linear-gradient(to right, #050608f4 0%, #050608b8 32%, #05060850 62%, #05060890 100%); }
#glow { top: 0; bottom: 0; height: auto; decorator: radial-gradient(circle at 56% 42%, #0070f038 0%, #0070f000 42%); }
#top { display: none; }
#brand { left: 52dp; top: 26dp; width: 250dp; height: 76dp; }
nav { left: 40dp; right: auto; top: 128dp; width: 276dp; height: auto; display: block; }
tab { height: 52dp; line-height: 52dp; margin: 0 0 4dp; padding: 0 20dp; font-size: 23dp; border-bottom-width: 0; border-left: 4dp #0070f000;
      transition: padding-left background-color color 0.15s cubic-out; }
tab:hover { padding-left: 30dp; }
tab.active { border-left-color: #0070f0; decorator: linear-gradient(to right, #0070f050 0%, #0070f000 90%); background-color: #00000000; }
tab.play { width: auto; height: 84dp; line-height: 82dp; margin: 0 0 18dp; padding: 0; font-size: 40dp; border: 1dp #72aaff80; border-radius: 4dp; transform-origin: 0% 50%; transition: transform 0.12s cubic-out; }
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
    "esports": dict(grey=(208, 0.38), font="Oxanium", ground=BG, nav=None, about="an arena in neon: slanted plates with a light edge; the player's card on the left and the maps on the right", menu="""
#bg { decorator: image(bg.jpg cover); }
#shade { decorator: radial-gradient(circle at 100% 100%, #0070f050 0%, #0070f000 48%); }
#glow { height: 240dp; }
#floor { decorator: linear-gradient(to bottom, #04060cb0 0%, #04060c60 40%, #04060cf0 100%); }
tab { transform: skewX(-12deg); margin-right: 4dp; font-size: 16dp; }
tab.active { background-color: #0070f0; color: #fffffe; }
tab.play { margin: 0 28dp; border-radius: 0; border-width: 0 6dp 0 0; border-color: #8cc6ff; decorator: none; background-color: #0070f0; transform: skewX(-12deg); }  /* flat: a gradient would not lean with the plate */
tab.play.active { border-color: #8cc6ff; }
tab.play:hover { decorator: none; background-color: #197dff; border-color: #8cc6ff; transform: skewX(-12deg) scale(1.05); }
button.primary { border-radius: 0; border-right: 4dp #8cc6ff; }
chip.on, #page .sv-filters chip.on { border-right: 3dp #8cc6ff; }
@media (max-width: 1500dp) { tab { font-size: 14dp; } tab.play { margin: 0 20dp; } }
@media (max-width: 1100dp) { tab { font-size: 12dp; margin-right: 2dp; } tab.play { margin: 0 10dp; } }""", home="""
#hmpage #sv.hm .sv-main { flex-direction: row-reverse; }
#sv.hm .profile { border-left-width: 0; border-right: 1dp #2a2a33; }
#sv.hm card.tile { border-right: 3dp #2a2a33; transform-origin: 100% 50%; }
#sv.hm card.tile:hover { border-right-color: #8cc6ff; }"""),
    # These two are laid out on their own. "body": their Home, made of the pieces of the League one (pieces() below), with its whole style in "home"
    "industrial": dict(grey=(206, 0.05), lift=0.035, font="Saira Stencil One", shrink=0.84, ground='<div id="wall" class="layer"></div>', nav=RAIL, about="the panel of a machine: bolted steel plates, stencil letters, a rail of keys down the left with a strip of yellow and black", menu="""
@spritesheet plate { src: plate.png; plate-out: 0px 0px 128px 128px; plate-in: 36px 36px 56px 56px; }
#wall { decorator: image(steel-tile.png repeat); background-color: #30343a; image-color: #8a8f96; }
#glow { display: none; }
#floor { decorator: linear-gradient(to bottom, #00000000 0%, #00000080 100%); }
#top { top: 0; bottom: 0; right: auto; width: 132dp; height: auto; decorator: linear-gradient(to right, #3a3f45 0%, #24282c 88%, #0c0d0e 100%); background-color: #24282c; }
#rail { position: absolute; left: 132dp; top: 0; bottom: 0; width: 10dp; decorator: image(hazard-tile.png repeat); }
#brand { left: 26dp; top: 14dp; width: 80dp; height: 80dp; decorator: image(../../emblem.png contain); }
#brand.model { decorator: image(../../emblem.png contain); }
nav { left: 10dp; right: auto; top: 108dp; bottom: 14dp; width: 112dp; height: auto; display: flex; flex-direction: column; }
tab { flex: 0 0 auto; box-sizing: border-box; width: 112dp; height: 76dp; line-height: 18dp; margin: 0 0 8dp; padding: 12dp 0 0; text-align: center; font-size: 13dp; letter-spacing: 0; color: #d6dade;
      border: 1dp #101214; border-top-color: #80868c; border-radius: 3dp; decorator: linear-gradient(to bottom, #565c63 0%, #3a3f45 100%); }
tab icon { width: 28dp; height: 28dp; margin: 0 42dp 4dp; image-color: #d6dade; }
tab:hover { color: #ffffff; decorator: linear-gradient(to bottom, #6a7178 0%, #474d54 100%); }
tab.active { color: #fffffe; border-color: #101214; border-top-color: #147fff; background-color: #0070f0; decorator: linear-gradient(to bottom, #1158a9 0%, #0070f0 100%); }
tab.active icon, tab:hover icon { image-color: #ffffff; }
tab.play { width: 112dp; height: 112dp; line-height: 26dp; margin: 0 0 16dp; padding: 22dp 0 0; font-size: 19dp; letter-spacing: 0; border-width: 1dp; border-radius: 3dp; transform-origin: 0% 50%; }
tab.play icon { width: 38dp; height: 38dp; margin: 0 37dp 6dp; }
tab.danger { position: absolute; left: 0; bottom: 0; margin: 0; height: 44dp; padding: 12dp 0 0; }
tab.danger icon { display: none; }
button, chip, card, #page .sv-tools button, #page .sv-filters chip, #page #field, #page #sv-search, #page .cfg-nav, #page #cfg #opts, #page .sv-list, #page .sv-side { border-radius: 2dp; }
button { border-top-color: #80868c; decorator: linear-gradient(to bottom, #50565c 0%, #383d42 100%); }
button:hover { decorator: linear-gradient(to bottom, #646b72 0%, #474d54 100%); }
#page #sv-search, #page #field { background-color: #121416; border-color: #080909; }
#page .sv-list, #page .sv-side, #page .cfg-nav, #page #cfg #opts { background-color: #1d2023f4; border: 2dp #0a0b0c; border-top-color: #70767c; }
#page .cfg-head, #page .sv-sec { border-left-width: 0; padding-left: 0; }
#page sec { border-left-width: 0; border-radius: 2dp; margin-bottom: 2dp; }
#page sec.on { background-color: #0070f0; color: #fffffe; }
#page sec.on icon { image-color: #fffffe; }
#page { left: 174dp; right: 32dp; top: 28dp; bottom: 48dp; }
.ticker { left: 142dp; background-color: #00000000; }
#keys { left: 32dp; }
@media (max-width: 1500dp) { #page { left: 166dp; right: 24dp; top: 20dp; } #keys { left: 24dp; } tab { padding-left: 0; padding-right: 0; font-size: 13dp; } tab.play { width: 112dp; margin: 0 0 12dp; font-size: 19dp; } }
@media (max-width: 1100dp) { #top { width: 92dp; } #rail { left: 92dp; } #brand { display: block; left: 20dp; top: 8dp; width: 52dp; height: 52dp; } nav { left: 6dp; width: 80dp; top: 68dp; } tab, tab.play { width: 80dp; font-size: 11dp; padding-left: 0; padding-right: 0; } tab icon { margin: 0 26dp 2dp; } tab.play icon { margin: 0 21dp 2dp; } tab.play { height: 92dp; padding-top: 14dp; } #page { left: 116dp; right: 12dp; } .ticker { left: 102dp; } #keys { left: 14dp; } }
@media (max-height: 800dp) { nav { top: 76dp; } #brand { top: 6dp; height: 62dp; } tab { height: 62dp; padding-top: 6dp; margin-bottom: 5dp; } tab.play { height: 88dp; padding-top: 12dp; margin-bottom: 9dp; } tab.danger { height: 36dp; padding-top: 8dp; } }""", home="""
#sv.hm { bottom: 0; }
plate { display: block; position: relative; box-sizing: border-box; decorator: ninepatch(plate-out, plate-in, 0.5); }
.walls { display: flex; flex: 1; min-height: 0; }
.who { flex: 0 0 30%; margin-right: 16dp; padding: 0; }
#sv.hm #hm-figure { position: absolute; left: 20dp; right: 20dp; top: 24dp; bottom: 92dp; height: auto; margin: 0; decorator: radial-gradient(ellipse farthest-side at 50% 60%, #9aa4ae50, #9aa4ae00); }
.who .profile-top { position: absolute; left: 40dp; right: 40dp; bottom: 20dp; height: 64dp; cursor: pointer; text-align: center; }
.who .profile-top b { display: block; font-family: "Saira Stencil One"; font-size: 34dp; line-height: 40dp; white-space: nowrap; overflow: hidden; color: #ffffff; }
.who .profile-top span { display: block; font-size: 13dp; line-height: 18dp; color: #c3c8cd; }
.who .profile-top:hover b { color: #147fff; }
.work { display: flex; flex-direction: column; flex: 1; min-width: 0; }
.first { display: flex; flex: 0 0 168dp; margin-bottom: 16dp; }
.start { flex: 1; margin-right: 16dp; cursor: pointer; transition: transform 0.12s cubic-out; }
.start:hover { transform: scale(1.015); }
.start band { display: block; position: absolute; left: 40dp; right: 40dp; bottom: 20dp; height: 14dp; decorator: image(hazard-tile.png repeat); }
.start b { display: block; margin: 20dp 40dp 0; font-family: "Saira Stencil One"; font-size: 72dp; line-height: 84dp; color: #ffffff; white-space: nowrap; }
.start span { display: block; margin: 0 40dp; font-size: 15dp; line-height: 20dp; color: #c3c8cd; }
.start:hover b { color: #147fff; }
.tape { flex: 0 0 42%; padding: 16dp 36dp 14dp; display: flex; flex-direction: column; }
#sv.hm .tape .hm-sec { margin: 0 0 4dp; font-family: "Saira Stencil One"; font-size: 17dp; }
#sv.hm .hm-sec icon { display: none; }
.tape .hm-demos { flex: 1; min-height: 0; overflow-y: auto; }
.maps { display: flex; flex-direction: column; flex: 1; min-height: 0; padding: 20dp 32dp 18dp 36dp; }
#sv.hm .maps .sv-tools { flex: 0 0 46dp; margin: 0; }
#sv.hm .maps .sv-tools b.h { display: block; flex: 0 0 auto; margin-right: 18dp; font-family: "Saira Stencil One"; font-size: 30dp; line-height: 46dp; color: #ffffff; white-space: nowrap; }
#sv.hm #field { font-size: 16dp; }
#sv.hm .sv-tiles { display: flex; flex-wrap: wrap; align-content: flex-start; flex: 1; min-height: 0; overflow-y: auto; }
#sv.hm card.tile { flex: 0 0 31.6%; width: 31.6%; height: 196dp; margin: 0 1.2% 12dp 0; border: 2dp #0a0b0c; border-top-color: #70767c; border-radius: 2dp; background-color: #2b2f33; }
#sv.hm card.tile:hover { border-color: #0070f0; background-color: #383d42; }
#sv.hm shot { position: absolute; left: 0; top: 0; width: 100%; height: 144dp; clip: always; }
#sv.hm shot img { width: 100%; height: 190dp; top: -20dp; }
#sv.hm shot .map-mode { display: block; text-align: center; font-family: "Saira Stencil One"; font-size: 24dp; line-height: 140dp; color: #ffffff; }
#sv.hm .map-summary { position: absolute; left: 12dp; right: 12dp; bottom: 5dp; height: 38dp; white-space: nowrap; overflow: hidden; }
#sv.hm .map-title { display: block; font-family: "Saira Stencil One"; font-size: 18dp; line-height: 21dp; color: #ffffff; text-transform: uppercase; }
#sv.hm .map-info { display: block; font-size: 13dp; line-height: 16dp; color: #b4babf; }
.sv-tiles button.hm-more { height: 24dp; }
.plugs { display: flex; flex: 0 0 auto; margin-top: 14dp; }
#sv.hm .plugs .hm-me { flex: 1 1 0; min-width: 0; flex-wrap: nowrap; margin: 0 12dp 0 0; padding: 9dp 12dp; font-size: 14dp; border: 1dp #0a0b0c; border-top-color: #80868c; border-radius: 2dp; color: #d6dade; background-color: #3a3f45; decorator: linear-gradient(to bottom, #50565c 0%, #383d42 100%); }
#sv.hm .plugs .hm-me:last-child { margin-right: 0; }
#sv.hm .plugs .hm-me:hover { decorator: linear-gradient(to bottom, #646b72 0%, #474d54 100%); }
#sv.hm .plugs .hm-me icon { flex: 0 0 20dp; width: 20dp; height: 20dp; margin-right: 8dp; }
#sv.hm .hm-swap { text-decoration: none; color: #ffffff; overflow: hidden; }
#sv.hm #resume { flex: 0 0 auto; margin: 0 0 14dp; }
@media (max-width: 1500dp) { .who { flex: 0 0 27%; } .first { flex: 0 0 132dp; margin-bottom: 12dp; } .start b { margin-top: 12dp; font-size: 48dp; line-height: 58dp; } #sv.hm .maps .sv-tools b.h { display: none; } #sv.hm card.tile { height: 150dp; } #sv.hm shot { height: 98dp; } #sv.hm shot .map-mode { line-height: 96dp; } .tape { padding-left: 26dp; padding-right: 26dp; } .d-date { display: none; } #sv.hm .plugs .hm-me b { display: none; } }
@media (max-width: 1000dp) { .who { display: none; } }
@media (max-height: 700dp) { .plugs { margin-top: 8dp; } }""", body="""  [ALERTS]
  <div class="walls">
    <plate class="who" data-if="my_player"><div id="hm-figure"></div>[NAME]</plate>
    <div class="work">
      [RESUME]
      <div class="first">
        <plate class="start" data-event-click="page = 'servers'"><b>Play</b><span>Find a server with people in it</span><band></band></plate>
        <plate class="tape">[DEMOS]</plate>
      </div>
      <plate class="maps">[TOOLS][FILTERS][TILES]</plate>
      <div class="plugs">[SERVICES]</div>
    </div>
  </div>"""),
    "classico": dict(grey=(27, 0.30), lift=0.02, font="Quake", shrink=0, ground='<div id="back" class="layer" data-if="!can_resume"></div>', nav=WORDS, about="Quake's own menu, better: words down the middle that the arrow keys walk, brown stone and bronze, all in the letters of charset 21, and the game behind it", menu="""
@spritesheet frame { src: ../themes/classico/frame.png; frame-out: 0px 0px 96px 96px; frame-in: 20px 20px 56px 56px; }
@keyframes turn { from { transform: perspective(600dp) rotateY(0deg); } to { transform: perspective(600dp) rotateY(360deg); } }
body { background-color: #0c0704b8; }
#back { decorator: image(../themes/classico/stone-tile.png repeat); background-color: #2c1f14; }
#glow { display: none; }
#floor { decorator: radial-gradient(ellipse farthest-corner at 50% 45%, #00000000 30%, #000000b0 100%); }
#top, #brand, #keys { display: none; }
.ticker { display: none; }
/* On a page: a line of words at the top. At the beginning: the menu */
nav { left: 40dp; right: 40dp; top: 20dp; height: 44dp; justify-content: center; }
tab { height: 44dp; line-height: 44dp; margin: 0 2dp; padding: 0 12dp; font-size: 20dp; letter-spacing: 0; color: #ffd3a0; border-bottom-width: 0; }
tab i { display: none; }
tab:hover, tab.cur { color: #ffffff; background-color: #00000000; }
tab.active { color: #ffffff; background-color: #00000000; decorator: ninepatch(frame-out, frame-in, 0.5); }
tab.play { width: auto; height: 44dp; line-height: 44dp; margin: 0 2dp; padding: 0 12dp; font-size: 20dp; letter-spacing: 0; color: #ffd3a0; border-width: 0; background-color: #00000000; decorator: none; }
tab.play:hover { background-color: #00000000; decorator: none; transform: none; color: #ffffff; }
tab.play.active { color: #ffffff; background-color: #00000000; decorator: ninepatch(frame-out, frame-in, 0.5); }
tab.danger, tab.danger:hover { margin: 0 2dp; color: #ffd3a0; }
tab.only { display: none; }
nav.main { z-index: 1; left: 50%; right: auto; margin-left: -360dp; top: 50%; margin-top: -290dp; width: 620dp; height: auto; display: block; }
nav.main tab, nav.main tab.play { height: 62dp; line-height: 62dp; margin: 0; padding: 0 0 0 84dp; font-size: 50dp; text-align: left; decorator: none; position: relative; }
nav.main tab.only { display: block; }
nav.main tab.sub { display: none; }
nav.main tab:hover i, nav.main tab.cur i { display: block; position: absolute; left: 6dp; top: 3dp; width: 56dp; height: 56dp; decorator: image(../emblem.png contain); animation: 1.6s linear infinite turn; }
#plaque { position: absolute; left: 50%; margin-left: -540dp; top: 50%; margin-top: -310dp; width: 130dp; height: 560dp; decorator: ninepatch(frame-out, frame-in, 0.8); }
#plaque i { display: block; position: absolute; left: -185dp; top: 235dp; width: 500dp; height: 90dp; decorator: image(../logo.png contain); transform: rotate(-90deg); }
#page { top: 84dp; bottom: 28dp; }
button, chip, card, tag, #page .sv-tools button, #page .sv-filters chip, #page #field, #page #sv-search, #page sec, #page seg, #page swatch, #page #unsaved, #page .cf-row, #page .cf-field, #page wtbtn,
#page #cfg .cfg-ctl button, #page #cfg .cfg-ctl chip, #page #cfg #cfgs button, #page #sv card.tile { border-radius: 0; }
#page .sv-list, #page .sv-side, #page .cfg-nav, #page #cfg #opts { border-width: 0; border-radius: 0; background-color: #00000000; decorator: ninepatch(frame-out, frame-in, 0.5); }
#page .sv-list, #page #cfg #opts, #page .cfg-nav { padding: 10dp; box-sizing: border-box; }
button, chip, tag, #page sec, #page mapname, #page #sv card.tile tag, #page .sv-tools button, #page .sv-filters chip, #page #cfg .cfg-ctl button, #page #cfg .cfg-ctl chip, #page #cfg #cfgs button { font-family: "Saira Condensed"; font-weight: bold; font-size: 17dp; letter-spacing: 1dp; }
#page mapname { font-size: 27dp; }
#page tag { font-size: 14dp; }
#page go button { font-size: 14dp; }
#page .sv-title, #page .sv-map { color: #ffffff; }
button, button.primary { border: 2dp #a87442; border-right-color: #54361e; border-bottom-color: #54361e; background-color: #3a2717; }
button.primary { background-color: #0070f0; }
#page .cfg-head, #page .sv-sec { border-left-width: 0; padding-left: 0; color: #ffd3a0; }
#page .sv-sec { height: auto; line-height: 20dp; }
#page sec { border-left-width: 0; color: #ffd3a0; }
#page sec icon { display: none; }
#page sec:hover, #page sec.on { color: #ffffff; }
#page sec.on { background-color: #00000060; }
#up-version { right: 24dp; bottom: 8dp; }
@media (max-width: 1500dp) { nav { top: 10dp; left: 12dp; right: 12dp; } tab, tab.play { padding: 0 8dp; margin: 0; font-size: 20dp; width: auto; } #page { top: 62dp; } }
@media (max-width: 1100dp) { #plaque { display: none; } nav.main { margin-left: -260dp; } tab, tab.play { font-size: 10dp; padding: 0 6dp; } }
@media (max-height: 760dp) { nav.main { margin-top: -228dp; } nav.main tab, nav.main tab.play { height: 50dp; line-height: 50dp; font-size: 40dp; } #plaque { margin-top: -240dp; height: 480dp; } #plaque i { top: 195dp; } nav.main tab:hover i, nav.main tab.cur i { top: 1dp; width: 48dp; height: 48dp; } }""", home="""
#sv.hm { bottom: 0; }
.local { display: flex; flex-direction: column; flex: 1; min-width: 0; min-height: 0; }
.h { display: none; }
#sv.hm #hm-figure { position: absolute; left: 50%; margin-left: 290dp; width: 460dp; top: 50%; margin-top: -350dp; height: 640dp; decorator: none; }
.mine { position: absolute; left: 50%; margin-left: -540dp; width: 1290dp; bottom: 0; display: flex; }
#sv.hm .mine .hm-me { flex: 1 1 0; min-width: 0; flex-wrap: nowrap; margin: 0 8dp 0 0; padding: 12dp 14dp; font-size: 14dp; border-width: 0; color: #dcc9b2; decorator: ninepatch(frame-out, frame-in, 0.5); }
#sv.hm .mine .hm-me:last-child { margin-right: 0; }
#sv.hm .mine .hm-me:hover { color: #ffffff; }
#sv.hm .mine .hm-me icon { display: none; }
#sv.hm .hm-swap { text-decoration: none; color: #ffc27a; overflow: hidden; }
#sv.hm #field { font-size: 16dp; }
.places { display: flex; flex: 1; min-height: 0; }
.places .side { flex: 0 0 360dp; margin-left: 16dp; padding: 16dp 18dp; box-sizing: border-box; display: flex; flex-direction: column; decorator: ninepatch(frame-out, frame-in, 0.5); }
.places .hm-demos { flex: 1; min-height: 0; overflow-y: auto; }
#sv.hm .hm-sec { margin: 0 0 8dp; font-family: Quake; font-size: 20dp; color: #ffd3a0; }
#sv.hm .hm-sec icon { display: none; }
#sv.hm .sv-tiles { display: flex; flex-wrap: wrap; align-content: flex-start; flex: 1; min-height: 0; overflow-y: auto; }
#sv.hm card.tile { flex: 0 0 23.8%; width: 23.8%; height: 214dp; margin: 0 1.1% 14dp 0; border-width: 0; background-color: #00000000; decorator: ninepatch(frame-out, frame-in, 0.5); }
#sv.hm card.tile:hover { background-color: #00000000; decorator: ninepatch(frame-out, frame-in, 0.5); }
#sv.hm shot { display: block; width: auto; height: 148dp; margin: 9dp 9dp 0; clip: always; }
#sv.hm shot img { width: 100%; height: 200dp; top: -20dp; }
#sv.hm shot .map-mode { display: block; text-align: center; font-family: Quake; font-size: 20dp; line-height: 150dp; color: #ffffff; }
#sv.hm .map-summary { position: absolute; left: 14dp; right: 14dp; bottom: 10dp; height: 42dp; white-space: nowrap; overflow: hidden; }
#sv.hm .map-title { display: block; font-family: Quake; font-size: 20dp; line-height: 24dp; color: #ffd3a0; }
#sv.hm card.tile:hover .map-title { color: #ffffff; }
#sv.hm .map-info { display: block; font-size: 13dp; line-height: 17dp; color: #cdb89f; }
@media (max-width: 1500dp) { #sv.hm #hm-figure { margin-left: 230dp; width: 380dp; } .mine { left: 12dp; right: 12dp; margin-left: 0; width: auto; } #sv.hm .mine .hm-me b { display: none; } #sv.hm card.tile { flex: 0 0 31.9%; width: 31.9%; height: 180dp; } #sv.hm shot { height: 114dp; } .places .side { flex: 0 0 280dp; } .d-date { display: none; } }
@media (max-width: 1250dp) { #sv.hm #hm-figure { display: none; } }
@media (max-height: 760dp) { #sv.hm #hm-figure { margin-top: -270dp; height: 480dp; } }""", body="""  [GAME]
  <div data-if="!local"><div id="hm-figure" data-if="my_player"></div><div class="mine">[SERVICES]</div></div>
  <div class="local" data-if="local">
    [TOOLS][FILTERS]
    <div class="places">[TILES]<div class="side">[DEMOS]</div></div>
  </div>"""),
}


def greys(text, grey, lift=0):
    def one(m):
        h, l, s = colorsys.rgb_to_hls(*(int(m[1][i:i + 2], 16) / 255 for i in (0, 2, 4)))
        if s > 0.4 or l >= 0.45:
            return m[0]
        return "#" + "".join(f"{round(c * 255):02x}" for c in colorsys.hls_to_rgb(grey[0] / 360, l + (lift if l > 0.05 else 0), grey[1])) + (m[2] or "")
    return re.sub(r"#([0-9a-fA-F]{6})([0-9a-fA-F]{2})?\b", one, text)


def letters(text, font, shrink=0.78):
    if not font:
        return text
    if not shrink:  # a charset: square letters, drawn well only at whole pixels of it
        return re.sub(r'font-family: "Saira Condensed";([^{}]*?)font-size: (\d+)dp', lambda m: f"font-family: {font};{m[1]}font-size: {20 if int(m[2]) < 28 else 30}dp", re.sub(r"letter-spacing: [\d.]+dp", "letter-spacing: 0", text)).replace('"Saira Condensed"', font)
    text = text.replace('"Saira Condensed"', f'"{font}"' if " " in font else font).replace("font-weight: 900", "font-weight: bold")  # a wider face: the large sizes shrink
    return re.sub(r"font-size: (\d+)dp", lambda m: f"font-size: {round(int(m[1]) * shrink)}dp" if int(m[1]) > 15 else m[0], text)


def pieces(home):
    """The parts of the League's Home that every other Home is made of: a change there reaches them all."""
    def cut(a, b):
        i = home.index(a)
        return home[i:home.index(b, i)].strip()
    return {
        "ALERTS": cut('<div id="status"', '<div class="sv-main">'),
        "GAME": cut('<div id="status"', '<div class="sv-main">').replace('"game_row &amp;&amp;', '"local &amp;&amp; game_row &amp;&amp;'),  # Classic: the words have "Back to the game"
        "TOOLS": cut('<div class="sv-tools">\n', '<div class="sv-filters">').replace('<div class="sv-tools">', '<div class="sv-tools"><b class="h">Local game</b>', 1),
        "FILTERS": cut('<div class="sv-filters">\n', '<div class="sv-tiles">'),
        "TILES": cut('<div class="sv-tiles">', '\n    </div>\n    <div class="portrait"'),
        "RESUME": cut('<button id="resume"', '<div class="profile-top"'),
        "NAME": cut('<div class="profile-top"', '<div class="hm-sec">'),
        "DEMOS": cut('<div class="hm-sec">', '<div class="hm-me"'),
        "SERVICES": cut('<div class="hm-me"', '\n    </div>\n  </div>\n</div>'),
    }


def made(name, t):
    league = UI / "themes" / "qwleague"
    for part in ("menu", "home"):
        if part not in t:
            continue
        text = (league / f"{part}.rml").read_text(encoding="utf-8")
        head, style, rest = re.split(r"(?<=<style>\n)|(?=</style>)", text)
        style = re.sub(r"/\* (Theme|Home) .*?\*/", lambda m: f"/* {'Menu' if part == 'menu' else 'Home'} of the \"{name}\" theme: {t['about']}.\n   Written by tools/menu_themes.py from the League one: change it there. */", style, count=1, flags=re.S)
        if part == "menu":
            style = re.sub(r"@spritesheet ground .*?\n|#ground.*?\n", "", style)
            rest = re.sub(r'<div id="ground".*?\n', t["ground"] + "\n" if t["ground"] else "", rest)
            if t["nav"]:
                rest = re.sub(r"<nav>.*?</nav>", lambda m: t["nav"], rest, flags=re.S)
        own = t[part].strip()
        if part == "home" and "body" in t:
            style = style[:style.index("*/") + 3]
            body = re.sub(r"\[([A-Z]+)\]", lambda m, have=pieces(text.replace("\r\n", "\n")): have[m[1]], t["body"])
            a, b = rest.index('<div id="sv" class="hm">'), rest.index('<div id="hm-body">')
            rest = rest[:a] + '<div id="sv" class="hm">\n' + body + "\n</div>\n" + rest[b:]
        text = head + greys(letters(style, t["font"], t.get("shrink", 0.78)), t["grey"], t.get("lift", 0)) + (own if "lift" in t else greys(own, t["grey"])) + "\n" + rest
        to = UI / "rml" if name == "classico" else UI / "themes" / name
        if name == "classico":
            text = text.replace("../../rml/", "").replace("../../", "../")
        (to / f"{part}.rml").write_text(text, encoding="utf-8", newline="\r\n")
        assert text.count("{{") == text.count("}}") and "ground" not in re.sub("background", "", style)


for name, theme in THEMES.items():
    made(name, theme)
    print(name)

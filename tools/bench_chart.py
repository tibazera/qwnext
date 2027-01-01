"""docs/images/benchmark.png for the README, from the numbers of docs/08 (31 December 2026). Needs Pillow.   python tools/bench_chart.py"""
from pathlib import Path
from PIL import Image, ImageDraw, ImageFont

ROOT = Path(__file__).resolve().parent.parent
BACK, CARD, INK, SOFT, OURS, THEIRS = (13, 17, 23), (22, 27, 34), (240, 243, 246), (150, 160, 172), (0, 122, 255), (92, 103, 117)
# the medians of docs/08-roteiro-superar-ezquake-fte.md; the map change of QWNext, QSS-M and Ironwail from its later round
CHARTS = [
    ("Frames per second", "one recorded match, 1920x1080, more is better", "%d", [
        ("QWNext, competitive look", 3808, 1), ("QWNext, full look", 3483, 1), ("FTE (Vulkan)", 3177, 0), ("FTE (OpenGL)", 3137, 0), ("QSS-M", 2991, 0), ("ezQuake", 2983, 0), ("Ironwail", 2934, 0)]),
    ("Changing the map", "less is better. Quake's own textures in every client, except in \"new textures\": ours in 2048, from the second visit to a map on", "%d ms", [
        ("QWNext", 18, 1), ("FTE (OpenGL)", 45, 0), ("QSS-M", 51, 0), ("Ironwail", 80, 0), ("QWNext, new textures", 102, 1), ("ezQuake", 121, 0), ("FTE (Vulkan)", 262, 0)]),
    ("Starting the game on dm3", "from the click to the map, less is better", "%d ms", [
        ("QSS-M", 473, 0), ("QWNext", 549, 1), ("Ironwail", 730, 0), ("FTE (OpenGL)", 1117, 0), ("FTE (Vulkan)", 1426, 0), ("ezQuake", 2069, 0)]),
]


def main():
    k = 2  # twice the size, for sharp screens
    font = lambda s, bold=False: ImageFont.truetype(str(ROOT / "ui/fonts/text" / ("IBMPlexSans-Bold.ttf" if bold else "IBMPlexSans-Regular.ttf")), s * k)
    w, row, head = 1000, 30, 74
    high = 130 + sum(head + len(c[3]) * row + 30 for c in CHARTS) + 62
    im = Image.new("RGB", (w * k, high * k), BACK)
    d = ImageDraw.Draw(im)
    logo = Image.open(ROOT / "ui/logo.png").convert("RGBA")
    logo = logo.resize((380 * k, 380 * k * logo.height // logo.width), Image.LANCZOS)
    im.paste(logo, (40 * k, 28 * k), logo)
    d.text(((w - 40) * k, 66 * k), "against other Quake clients", INK, font(22), anchor="rm")
    y = 130
    for title, note, unit, rows in CHARTS:
        d.rounded_rectangle([24 * k, y * k, (w - 24) * k, (y + head + len(rows) * row + 14) * k], 12 * k, CARD)
        d.text((48 * k, (y + 26) * k), title, INK, font(21, True), anchor="lm")
        d.text((48 * k, (y + 52) * k), note, SOFT, font(14), anchor="lm")
        top = max(v for _, v, _ in rows)
        for i, (name, v, ours) in enumerate(rows):
            at = y + head + i * row
            d.text((246 * k, (at + 12) * k), name, INK if ours else SOFT, font(15, bool(ours)), anchor="rm")
            end = 260 + 600 * v / top
            d.rounded_rectangle([260 * k, (at + 2) * k, end * k, (at + 22) * k], 4 * k, OURS if ours else THEIRS)
            d.text(((end + 10) * k, (at + 12) * k), unit % v, INK, font(15, True), anchor="lm")
        y += head + len(rows) * row + 30
    d.text((48 * k, (y + 14) * k), "31 December 2026, one computer with a Radeon RX 6800 XT, no v-sync, medians. QWNext's map changes: measured later, new textures on 1 January.", SOFT, font(13), anchor="lm")
    d.text((48 * k, (y + 36) * k), "Results change with the computer and the settings: in another run, on 26 December, FTE was the fastest in frames per second.", SOFT, font(13), anchor="lm")
    out = ROOT / "docs/images"
    out.mkdir(exist_ok=True)
    im.quantize(128).save(out / "benchmark.png", optimize=True)
    banner = Image.new("RGB", (1100, 300), BACK)
    big = Image.open(ROOT / "ui/logo.png").convert("RGBA")
    banner.paste(big, ((1100 - big.width) // 2, (300 - big.height) // 2), big)
    banner.save(out / "logo.png", optimize=True)


main()

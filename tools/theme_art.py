"""Draws the ground of the "qwleague" theme, dark facets in two halves that slide in, and our Q as the emblem of every theme
   (ui/emblem.png).
   python tools/theme_art.py            needs Pillow and numpy; the same pictures every time"""
import math, os, random
import numpy as np
from PIL import Image, ImageDraw, ImageFilter

HERE = os.path.join(os.path.dirname(__file__), '..', 'ui', 'themes', 'qwleague')
W, H = 1600, 900


def ground():
    rnd = random.Random(7)
    big = Image.new('RGB', (W * 2, H * 2), (8, 8, 10))
    d = ImageDraw.Draw(big)
    side, tall = 520, 450
    for row in range(-1, H * 2 // tall + 1):
        for col in range(-2, W * 2 // (side // 2) + 2):
            x, y, up = col * side / 2, row * tall, (row + col) % 2 == 0
            pts = [(x, y + tall), (x + side / 2, y), (x + side, y + tall)] if up else [(x, y), (x + side, y), (x + side / 2, y + tall)]
            away = abs((x + side / 2) / (W * 2) - 0.5) * 2  # lighter at the sides
            v = rnd.uniform(6, 13) + 9 * away * rnd.uniform(0.35, 1)
            d.polygon(pts, fill=(int(v), int(v), int(v * 1.12)))
    im = big.resize((W, H), Image.LANCZOS)
    a = np.asarray(im).astype(float)
    x = np.abs(np.linspace(-1, 1, W))[None, :, None]
    a += np.array([10, 10, 11]) * np.clip((x - 0.72) / 0.28, 0, 1) ** 2  # light along the edges
    im = Image.fromarray(np.clip(a, 0, 255).astype('uint8'))
    im.save(os.path.join(HERE, 'ground.png'), optimize=True)


def emblem(n=900):
    """The Q of our logo as it is in ui/logo.png, large; a little darker towards the floor, so the player stands out before it."""
    s = 4
    im = Image.new('RGBA', (n * s, n * s), (0, 112, 240, 0))
    d = ImageDraw.Draw(im)
    k = n * s / 592  # traced over the logo at three times its size, where the Q is 592 tall
    BLUE, DEEP, LIGHT = (0, 112, 250, 255), (0, 48, 138, 255), (64, 214, 252, 255)
    c, off = (268, 268), 7
    at = lambda p: ((p[0] + off + 24) * k, (p[1] + off) * k)
    disc = lambda r, fill: d.ellipse([at((c[0] - r, c[1] - r)), at((c[0] + r, c[1] + r))], fill=fill)
    def plate(pts, fill, round_):  # a polygon with round corners
        q = [at(p) for p in pts]
        d.polygon(q, fill=fill)
        d.line(q + q[:2], fill=fill, width=int(round_ * 2 * k), joint='curve')
        for x, y in q:
            d.ellipse([x - round_ * k, y - round_ * k, x + round_ * k, y + round_ * k], fill=fill)
    disc(266, BLUE), disc(223, LIGHT), disc(208, BLUE), disc(158, (0, 112, 240, 0))
    for a in (-81.5, 5, 98.5, 187):
        r, t = math.radians(a), math.radians(round((a + 90) / 90) * 90 - 90 + 8)
        cx, cy = c[0] + 211 * math.cos(r), c[1] + 211 * math.sin(r)
        box = lambda w, h: [(cx + x * math.cos(t) - y * math.sin(t), cy + x * math.sin(t) + y * math.cos(t)) for x, y in ((-w, -h), (w, -h), (w, h), (-w, h))]
        plate(box(25, 39), DEEP, 13), plate(box(17, 32), LIGHT, 4)
    plate([(280, 277), (459, 383), (516, 568), (351, 462)], DEEP, 8)
    d.polygon([at(p) for p in ((297, 298), (452, 392), (521, 573))], fill=LIGHT)
    d.polygon([at(p) for p in ((297, 298), (521, 573), (360, 458))], fill=BLUE)
    a = np.asarray(im.convert('RGBa').resize((n, n), Image.LANCZOS).convert('RGBA')).astype(float)
    a[..., :3] *= (1 - 0.45 * np.linspace(0, 1, n) ** 1.5)[:, None, None]
    Image.fromarray(np.clip(a, 0, 255).astype('uint8'), 'RGBA').save(os.path.join(HERE, '..', '..', 'emblem.png'), optimize=True)


def cold():
    """The pictures behind the other themes in the tone of the menu, whatever color they came in."""
    for name in ('cinematica', 'esports', 'industrial'):
        p = os.path.join(HERE, '..', name, 'bg.jpg')
        g = np.asarray(Image.open(p).convert('L')).astype(float)[..., None] * np.array([0.78, 0.98, 1.28])
        Image.fromarray(np.clip(g, 0, 255).astype('uint8')).save(p, quality=90)


if __name__ == '__main__':
    ground()
    emblem()

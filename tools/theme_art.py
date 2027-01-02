"""Draws the ground of the "qwleague" theme, dark facets in two halves that slide in, and our Q as the emblem of every theme
   (ui/emblem.png, in greys: each theme gives it its color with image-color).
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


def emblem(n=720):
    """The Q of our logo, cut in plates as a worn stencil."""
    s = 2
    m = Image.new('L', (n * s, n * s), 0)
    d = ImageDraw.Draw(m)
    c, r, w = n * s / 2, n * s * 0.40, n * s * 0.135
    ring = lambda q: [(c + q * math.cos(math.pi / 8 + k * math.pi / 4), c + q * math.sin(math.pi / 8 + k * math.pi / 4)) for k in range(8)]
    d.polygon(ring(r), fill=255)
    d.polygon(ring(r - w), fill=0)
    tail = [(0.54, 0.50), (0.68, 0.50), (0.95, 0.93), (0.80, 0.93)]
    grow = [(0.515, 0.475), (0.695, 0.475), (0.99, 0.955), (0.785, 0.955)]
    d.polygon([(a * n * s, b * n * s) for a, b in grow], fill=0)
    d.polygon([(a * n * s, b * n * s) for a, b in tail], fill=255)
    gap = int(n * s * 0.016)
    for x0, y0, x1, y1 in ((0.5, 0, 0.5, 0.3), (0, 0.5, 0.3, 0.5), (0.7, 0.36, 1, 0.36), (0.3, 0.7, 0.3, 1)):
        d.line([(x0 * n * s, y0 * n * s), (x1 * n * s, y1 * n * s)], fill=0, width=gap)
    m = m.resize((n, n), Image.LANCZOS)
    rng = np.random.default_rng(3)
    worn = np.zeros((n, n))
    for cell, part in ((180, 0.45), (60, 0.3), (15, 0.25)):
        g = Image.fromarray((rng.random((n // cell + 1, n // cell + 1)) * 255).astype('uint8')).resize((n, n), Image.BICUBIC)
        worn += np.asarray(g) / 255 * part
    grit = np.asarray(Image.fromarray((rng.random((n, n)) * 255).astype('uint8')).filter(ImageFilter.GaussianBlur(0.8))) / 255
    y = np.linspace(0, 1, n)[:, None]
    shade = np.clip(0.42 + worn * 0.85 - y * 0.35 + (grit - 0.5) * 0.5, 0.1, 1.1)
    alpha = np.asarray(m) / 255 * np.clip((worn + (grit - 0.5) * 0.9) * 3.2 - 0.35, 0.25, 1) * np.clip(1.35 - y * 0.75, 0, 1)
    out = np.zeros((n, n, 4))
    out[..., :3], out[..., 3] = (255 * shade)[..., None], alpha * 255
    Image.fromarray(np.clip(out, 0, 255).astype('uint8'), 'RGBA').save(os.path.join(HERE, '..', '..', 'emblem.png'), optimize=True)


if __name__ == '__main__':
    ground()
    emblem()

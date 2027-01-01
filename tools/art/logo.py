"""Draws the QWNext Q mark and program icon. The menu uses the complete artwork in ui/logo.png.

usage: python tools/art/logo.py      (run from the repository root)
"""
import math

from PIL import Image, ImageDraw

DEEP, BLUE, LIGHT, WHITE, DARK = (18, 44, 190), (38, 92, 255), (128, 226, 255), (244, 246, 250), (11, 13, 16)
CX, CY, R, W = 470, 440, 410, 180  # centre, outer radius and width of the ring, in a square of 1000


def turned(points, degrees, at=0):
    """Points around the origin, moved AT along x, turned (clockwise on the screen) and set at the centre of the ring."""
    c, s = math.cos(math.radians(degrees)), math.sin(math.radians(degrees))
    return [(CX + (x + at) * c - y * s, CY + (x + at) * s + y * c) for x, y in points]


def shapes(small):
    """(outline, colour) over the ring, from the back to the front."""
    out = []
    mid = R - W / 2
    if not small:
        for a in (-80, 10, 100, 190):  # the lit plates
            out.append((turned([(-44, -78), (44, -78), (58, -50), (58, 50), (44, 78), (-44, 78), (-58, 50), (-58, -50)], a, mid), DEEP))
            out.append((turned([(-26, -58), (26, -58), (26, 58), (-26, 58)], a, mid), LIGHT))
    long, wide = (290, 96) if not small else (300, 130)
    tip, back = (long, 0), (-long * 0.85, 0)  # the shard that is the leg of the Q
    if not small:
        out.append((turned([(back[0] - 40, 0), (0, -wide - 34), (long * 0.8, 0), (0, wide + 34)], 57, mid + 20), DEEP))
    out.append((turned([back, (0, -wide), tip], 57, mid + 20), LIGHT))
    out.append((turned([back, tip, (0, wide)], 57, mid + 20), BLUE if not small else LIGHT))
    return out


def mark(size, back=(0, 0, 0, 0), small=False):
    k = 4 * size / 1000
    im = Image.new("RGBA", (size * 4, size * 4), back)
    d = ImageDraw.Draw(im)
    disc = lambda r, c: d.ellipse([(CX - r) * k, (CY - r) * k, (CX + r) * k, (CY + r) * k], fill=c)
    disc(R, BLUE + (255,))
    if not small:
        disc(R - 62, LIGHT + (255,)), disc(R - 76, BLUE + (255,))
    disc(R - W, back)
    for path, colour in shapes(small):
        d.polygon([(x * k, y * k) for x, y in path], fill=colour + (255,))
    return im.convert("RGBa").resize((size, size), Image.LANCZOS).convert("RGBA")


def svg():
    ring = lambda r, w, c: '<circle cx="%d" cy="%d" r="%d" fill="none" stroke="#%02x%02x%02x" stroke-width="%d"/>' % ((CX, CY, r) + c + (w,))
    fill = lambda p, c: '<polygon points="%s" fill="#%02x%02x%02x"/>' % ((" ".join("%.0f,%.0f" % q for q in p),) + c)
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 1000">' + ring(R - W // 2, W, BLUE) + ring(R - 69, 14, LIGHT)
            + "".join(fill(p, c) for p, c in shapes(False)) + "</svg>\n")


if __name__ == "__main__":
    open("ui/logo.svg", "w", newline="\n").write(svg())
    sizes = (16, 24, 32, 48, 64, 128, 256)
    icons = [mark(n, small=n <= 32) for n in sizes]
    icons[-1].save("src/app/qwnext.ico", sizes=[(n, n) for n in sizes], append_images=icons[:-1])

"""Draws the QWNext logo: a Q made after our Quad, and NEXT. Writes logo.svg (the outlines of the Q), the menu's logo.png,
logo-next.png (the same with the place of the Q empty: the model turns there) and the program's icon.

usage: python tools/art/logo.py      (run from the repository root)
"""
import math

from PIL import Image, ImageDraw, ImageFont

DEEP, BLUE, LIGHT, WHITE, DARK = (18, 44, 190), (38, 92, 255), (128, 226, 255), (244, 246, 250), (11, 13, 16)
ASPECT = 2.6  # Screens::logoBox knows it too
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


def lockup(h, with_q):
    im = Image.new("RGBA", (round(h * ASPECT), h), (0, 0, 0, 0))
    if with_q:
        im.alpha_composite(mark(h))
    big = 4
    font = ImageFont.truetype("ui/fonts/Oxanium.ttf", 1000)
    font.set_variation_by_axes([800])
    word = Image.new("L", (4200, 1400), 0)
    x = 40
    for ch in "NEXT":
        ImageDraw.Draw(word).text((x, 1100), ch, font=font, fill=255, anchor="ls")
        x += font.getlength(ch) + 30
    word = word.crop(word.getbbox())
    room = im.width - round(h * 1.02)
    word = word.resize((room, round(word.height * room / word.width)), Image.LANCZOS)
    im.paste(WHITE + (255,), (im.width - room, round(h * CY / 1000 - word.height / 2)), word)
    return im


def svg():
    ring = lambda r, w, c: '<circle cx="%d" cy="%d" r="%d" fill="none" stroke="#%02x%02x%02x" stroke-width="%d"/>' % ((CX, CY, r) + c + (w,))
    fill = lambda p, c: '<polygon points="%s" fill="#%02x%02x%02x"/>' % ((" ".join("%.0f,%.0f" % q for q in p),) + c)
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1000 1000">' + ring(R - W // 2, W, BLUE) + ring(R - 69, 14, LIGHT)
            + "".join(fill(p, c) for p, c in shapes(False)) + "</svg>\n")


if __name__ == "__main__":
    open("ui/logo.svg", "w", newline="\n").write(svg())
    lockup(320, True).save("ui/logo.png", optimize=True)
    lockup(320, False).save("ui/logo-next.png", optimize=True)
    sizes = (16, 24, 32, 48, 64, 128, 256)
    icons = [mark(n, small=n <= 32) for n in sizes]
    icons[-1].save("src/app/qwnext.ico", sizes=[(n, n) for n in sizes], append_images=icons[:-1])

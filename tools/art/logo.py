"""Draws the QWNext logo from its outlines: logo.svg (master), the menu's logo.png and the program's icon.

usage: python tools/art/logo.py      (run from the repository root; writes ui/logo.svg, ui/logo.png and src/app/qwnext.ico)
"""
from PIL import Image, ImageDraw

ORANGE, WHITE, DARK = (255, 122, 0), (255, 255, 255), (11, 13, 16)
# Points of a path; a tuple of three points is a Bezier curve to the last one.
SWOOSH = [(891, 64), ((863, 52), (834, 47), (803, 47)), ((615, 47), (441, 215), (441, 357)), ((441, 435), (495, 482), (571, 482)),
          ((593, 482), (614, 479), (634, 474)), (602, 525), (652, 525), (937, 383), (733, 525), (786, 525), (1004, 347), (708, 435),
          (719, 410), (705, 413), (712, 393), ((684, 402), (658, 409), (632, 409)), ((575, 409), (540, 374), (540, 322)),
          ((540, 205), (700, 40), (891, 64))]
N = [(705, 413), (793, 163), (886, 133), (954, 256), (1012, 93), (1104, 63), (1009, 332), (911, 360), (848, 244), (797, 389)]
WORD = [
    [(210, 551), (333, 551), (361, 578), (361, 656), (338, 679), (370, 709), (311, 709), (288, 686), (210, 686), (180, 656), (180, 578)],
    [(368, 551), (419, 551), (450, 629), (483, 551), (524, 551), (557, 629), (588, 551), (639, 551), (582, 686), (537, 686), (503, 608), (470, 686), (425, 686)],
    [(652, 551), (701, 551), (773, 626), (773, 551), (820, 551), (820, 686), (769, 686), (699, 614), (699, 686), (652, 686)],
    [(841, 551), (988, 551), (988, 586), (889, 586), (889, 603), (968, 603), (968, 634), (889, 634), (889, 651), (988, 651), (988, 686), (841, 686)],
    [(1001, 551), (1057, 551), (1089, 588), (1121, 551), (1176, 551), (1116, 618), (1178, 686), (1121, 686), (1088, 648), (1056, 686), (1000, 686), (1060, 618)],
    [(1188, 551), (1353, 551), (1353, 586), (1295, 586), (1295, 686), (1245, 686), (1245, 586), (1188, 586)]]
HOLE = [(226, 586), (316, 586), (316, 647), (226, 647)]  # the Q's counter
SYMBOL_BOX = (441, 47, 1104, 525)


def flat(path):
    out = []
    for p in path:
        if isinstance(p[0], tuple):
            a, (b, c, d) = out[-1], p
            for i in range(1, 41):
                t = i / 40
                u = 1 - t
                out.append(tuple(u**3 * a[k] + 3 * u * u * t * b[k] + 3 * u * t * t * c[k] + t**3 * d[k] for k in (0, 1)))
        else:
            out.append(p)
    return out


def draw(size, shapes, back=(0, 0, 0, 0)):
    """shapes: (path, colour or None to cut out, scale, dx, dy), drawn four times larger and reduced."""
    im = Image.new("RGBA", (size[0] * 4, size[1] * 4), back)
    d = ImageDraw.Draw(im)
    for path, colour, s, dx, dy in shapes:
        d.polygon([((x * s + dx) * 4, (y * s + dy) * 4) for x, y in flat(path)], fill=colour + (255,) if colour else back)
    small = im.convert("RGBa").resize(size, Image.LANCZOS).convert("RGBA")
    return small


def symbol(size, back=(0, 0, 0, 0), fill=0.92):
    x0, y0, x1, y1 = SYMBOL_BOX
    s = size * fill / (x1 - x0)
    dx, dy = size / 2 - (x0 + x1) / 2 * s, size / 2 - (y0 + y1) / 2 * s
    return draw((size, size), [(SWOOSH, ORANGE, s, dx, dy), (N, WHITE, s, dx, dy)], back)


def lockup(h):
    """Symbol, then the name at its right."""
    x0, y0, x1, y1 = SYMBOL_BOX
    s = h / (y1 - y0)
    w = h * 0.52 / 135                      # the letters are 135 high
    dx, dy = (x1 - x0) * s + h * 0.10 - 180 * w, h * 0.25 - 551 * w
    size = (round((x1 - x0) * s + h * 0.10 + (1353 - 180) * w) + 1, h)
    return draw(size, [(SWOOSH, ORANGE, s, -x0 * s, -y0 * s), (N, WHITE, s, -x0 * s, -y0 * s)]
                + [(p, WHITE, w, dx, dy) for p in WORD] + [(HOLE, None, w, dx, dy)])


def svg():
    def d(path):
        out = ["M%g %g" % path[0]]
        for p in path[1:]:
            out.append("C" + " ".join("%g %g" % q for q in p) if isinstance(p[0], tuple) else "L%g %g" % p)
        return "".join(out) + "Z"
    return ('<svg xmlns="http://www.w3.org/2000/svg" viewBox="160 27 1214 702"><path fill="#ff7a00" d="%s"/><path fill="#fff" fill-rule="evenodd" d="%s"/></svg>\n'
            % (d(SWOOSH), d(N) + "".join(d(p) for p in WORD) + d(HOLE)))


if __name__ == "__main__":
    open("ui/logo.svg", "w", newline="\n").write(svg())
    lockup(320).save("ui/logo.png", optimize=True)
    symbol(256, DARK + (255,)).save("src/app/qwnext.ico", sizes=[(n, n) for n in (16, 24, 32, 48, 64, 128, 256)])

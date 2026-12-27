"""The pictures of NOXEN Recovery, drawn here: nothing is taken from elsewhere.

One idea, the same as the system's start: a silver N over a horizon, just
before its first light. What moves is that light; nothing else glows.
"""
import io
import math
import os

import numpy as np
from PIL import Image, ImageDraw

S = 4
HERE = os.path.dirname(os.path.abspath(__file__))
BLACK = (8, 9, 13)
SILVER, DIM, RED = (214, 218, 228), (122, 128, 144), (255, 92, 84)
ICE, AMBER, EMBER = (96, 138, 255), (255, 170, 60), (255, 84, 70)
STEPS = 16


def horizon(w, h, color, at=None, top=0.62):
    """The edge of a world, lit where the light is (0 left, 1 right)"""
    y, x = np.mgrid[0:h, 0:w].astype(np.float32)
    r = w * 1.55
    cy = h * top + r
    d = np.hypot(x - w / 2, y - cy) - r  # over the edge: more than 0
    u = x / w
    lit = 0.34 * np.exp(-((u - 0.5) / 0.42) ** 2)
    if at is not None:
        lit = lit * 0.75 + 0.95 * np.exp(-((u - at) / 0.13) ** 2)
    air = np.where(d > 0, np.exp(-d / (h * 0.17)), np.exp(d / 5.0)) * lit
    edge = np.exp(-(d / 1.7) ** 2) * (lit * 1.25 + 0.05)
    c = np.array(color, np.float32)
    im = np.array(BLACK, np.float32) + air[..., None] * c * 0.62 + edge[..., None] * (c * 0.35 + 165)
    # nothing is left at the sides of the picture
    fade = np.clip(np.minimum(y, h - 1 - y) / (h * 0.16), 0, 1)[..., None]
    im = np.array(BLACK, np.float32) * (1 - fade) + im * fade
    return Image.fromarray(np.clip(im, 0, 255).astype(np.uint8), "RGB").convert("RGBA")


def bar(w, h, r, fill, line=None):
    m = Image.new("L", (w * S, h * S), 0)
    ImageDraw.Draw(m).rounded_rectangle((0, 0, w * S - 1, h * S - 1), r * S, fill=0 if line else 255, outline=255, width=3 * S if line else 0)
    im = Image.new("RGBA", (w, h), (line or fill) + (0,))
    im.putalpha(m.resize((w, h), Image.LANCZOS))
    return im


class Pen:
    """Lines with round ends on a field of 24 x 24"""

    def __init__(self, size, color, w=1.5):
        self.k = size * S / 24
        self.size, self.color, self.w = size, color, w * size * S / 24
        self.im = Image.new("L", (size * S, size * S), 0)
        self.d = ImageDraw.Draw(self.im)

    def line(self, *p):
        q = [(x * self.k, y * self.k) for x, y in p]
        self.d.line(q, 255, round(self.w), joint="curve")
        r = self.w / 2
        for x, y in q:
            self.d.ellipse((x - r, y - r, x + r, y + r), 255)
        return self

    def arc(self, cx, cy, r, a, b):
        n = max(8, int(abs(b - a) / 4))
        return self.line(*[(cx + r * math.cos(math.radians(a + (b - a) * i / n)), cy + r * math.sin(math.radians(a + (b - a) * i / n))) for i in range(n + 1)])

    def dot(self, x, y, r=1.0):
        self.d.ellipse([v * self.k for v in (x - r, y - r, x + r, y + r)], 255)
        return self

    def box(self, x, y, w, h, r):
        self.arc(x + r, y + r, r, 180, 270).arc(x + w - r, y + r, r, 270, 360).arc(x + w - r, y + h - r, r, 0, 90).arc(x + r, y + h - r, r, 90, 180)
        return self.line((x + r, y), (x + w - r, y)).line((x + w, y + r), (x + w, y + h - r)).line((x + w - r, y + h), (x + r, y + h)).line((x, y + h - r), (x, y + r))

    def part(self, pts, t):
        """The first t of a way through pts"""
        n = [math.dist(a, b) for a, b in zip(pts, pts[1:])]
        left, out = sum(n) * t, [pts[0]]
        for (a, b), z in zip(zip(pts, pts[1:]), n):
            if left <= 0:
                break
            f = min(1, left / z)
            out.append((a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f))
            left -= z
        return self.line(*out) if len(out) > 1 else self

    def done(self):
        o = Image.new("RGBA", (self.size, self.size), self.color + (0,))
        o.putalpha(self.im.resize((self.size, self.size), Image.LANCZOS))
        return o


ICONS = {
    "repair": lambda p: p.line((5, 19), (13, 11)).arc(15.6, 8.4, 4.3, 100, 350).line((15.4, 8.6), (18.6, 5.4)),
    "back": lambda p: p.arc(12, 12.5, 7.5, -140, 150).line((6.2, 3.4), (6.2, 7.9), (10.6, 7.9)),
    "snap": lambda p: p.box(4, 8, 16, 12, 2).line((6.6, 5.4), (17.4, 5.4)).line((8.8, 2.9), (15.2, 2.9)),
    "install": lambda p: p.line((12, 3.5), (12, 14.5)).line((7.5, 10.2), (12, 14.7), (16.5, 10.2)).line((4, 16), (4, 20), (20, 20), (20, 16)),
    "safe": lambda p: p.line((12, 3), (19.5, 6), (19.5, 11.5), (17.6, 16.4), (12, 21), (6.4, 16.4), (4.5, 11.5), (4.5, 6), (12, 3)),
    "reset": lambda p: p.arc(12, 12, 8, -60, 230).line((12, 7.5), (12, 12.4), (15, 14)),
    "erase": lambda p: p.line((4.5, 6.5), (19.5, 6.5)).line((9, 6), (9.6, 3.6), (14.4, 3.6), (15, 6)).line((6.4, 7), (7.4, 20.4), (16.6, 20.4), (17.6, 7)),
    "report": lambda p: p.line((6, 3.5), (15, 3.5), (18.6, 7), (18.6, 20.5), (6, 20.5), (6, 3.5)).line((9, 11), (15.4, 11)).line((9, 15), (13.4, 15)),
    "more": lambda p: p.line((4, 7), (20, 7)).line((4, 17), (20, 17)).dot(9, 7, 2.3).dot(15, 17, 2.3),
    "magic": lambda p: p.line((3.4, 15.4), (20.6, 15.4)).arc(12, 15.4, 5, 180, 360).line((12, 3.4), (12, 6.6)).line((4.8, 7), (6.8, 9)).line((19.2, 7), (17.2, 9)).line((7, 19.4), (17, 19.4)),
    "health": lambda p: p.line((3, 12.4), (7.4, 12.4), (9.8, 6), (13.6, 18.4), (16, 12.4), (21, 12.4)),
    "card": lambda p: p.line((9, 3.4), (19, 3.4), (19, 20.6), (5, 20.6), (5, 7.4), (9, 3.4)).line((10.6, 6.6), (10.6, 9.6)).line((13.4, 6.6), (13.4, 9.6)).line((16.2, 6.6), (16.2, 9.6)),
    "files": lambda p: p.line((3.6, 18.4), (3.6, 5.6), (9.4, 5.6), (11.6, 8.2), (20.4, 8.2), (20.4, 18.4), (3.6, 18.4)),
    "space": lambda p: p.arc(12, 12, 8.2, 0, 360).line((12, 12), (12, 3.8)).line((12, 12), (19, 16)),
    "screen": lambda p: p.box(5.4, 3, 13.2, 18, 2).line((10.6, 17.8), (13.4, 17.8)),
    "touch": lambda p: p.arc(12, 12, 2.6, 0, 360).arc(12, 12, 8, 200, 340).arc(12, 12, 8, 20, 160),
    "wifi": lambda p: p.arc(12, 18, 12, 225, 315).arc(12, 18, 7.4, 225, 315).dot(12, 18, 1.5),
    "usb": lambda p: p.line((12, 20.4), (12, 4)).line((9.4, 6.4), (12, 3.4), (14.6, 6.4)).line((12, 16), (6.8, 13), (6.8, 9.6)).line((12, 13.4), (17.2, 10.6), (17.2, 8)).dot(12, 20, 1.6),
    "power": lambda p: p.arc(12, 13, 7.4, -50, 230).line((12, 3.6), (12, 12)),
    "chip": lambda p: p.box(6.4, 6.4, 11.2, 11.2, 1.4).line((9.6, 3.2), (9.6, 6.2)).line((14.4, 3.2), (14.4, 6.2)).line((9.6, 17.8), (9.6, 20.8)).line((14.4, 17.8), (14.4, 20.8)).line((3.2, 9.6), (6.2, 9.6)).line((3.2, 14.4), (6.2, 14.4)).line((17.8, 9.6), (20.8, 9.6)).line((17.8, 14.4), (20.8, 14.4)),
    "lamp": lambda p: p.line((8, 3.4), (16, 3.4), (16, 7), (14, 10.4), (14, 20.6), (10, 20.6), (10, 10.4), (8, 7), (8, 3.4)).line((8, 7), (16, 7)).line((12, 13), (12, 15.4)),
    "key": lambda p: p.arc(8, 15.4, 4.2, 0, 360).line((11, 12.4), (19.6, 3.8)).line((16.4, 7), (19, 9.6)),
    "eye": lambda p: p.arc(12, 18, 11, 219, 321).arc(12, 5, 11, 39, 141).arc(12, 11.6, 2.8, 0, 360),
    "on": lambda p: p.box(3.6, 3.6, 16.8, 16.8, 4).line((7.6, 12.4), (10.8, 15.6), (16.6, 8.6)),
    "off": lambda p: p.box(3.6, 3.6, 16.8, 16.8, 4),
    "info": lambda p: p.arc(12, 12, 8.4, 0, 360).line((12, 11), (12, 16.4)).dot(12, 7.8, 1.1),
}
TICK, CROSS = [(4.4, 12.8), (9.8, 18), (19.8, 6.4)], [[(6, 6), (18, 18)], [(18, 6), (6, 18)]]


def draw(out):
    os.makedirs(out, exist_ok=True)
    pics = {}
    for n, c in (("ice", ICE), ("amber", AMBER), ("ember", EMBER)):
        pics["edge_" + n] = horizon(1080, 420, c, None)
    for i in range(STEPS):
        t = i / STEPS
        # there and back, slower at the ends, as a tide
        pics["light%03d" % (i + 1)] = horizon(1080, 300, ICE, 0.5 - 0.62 * math.cos(2 * math.pi * t))
        # the line under a title: light runs over it once
        x = np.linspace(0, 1, 936, dtype=np.float32)
        a = i / (STEPS - 1)
        run = 1 - (1 - a) ** 3
        v = np.where(x <= run, 0.16, 0.0) + (1 - a) * 0.84 * np.exp(-((x - run) / 0.05) ** 2)
        g = np.zeros((3, 936, 4), np.uint8)
        g[..., :3] = SILVER
        g[..., 3] = (np.clip(v, 0, 1) * 255).astype(np.uint8)
        pics["rule%03d" % (i + 1)] = Image.fromarray(g, "RGBA")
        p = Pen(150, SILVER, 1.5)
        p.part(TICK, min(1, (i + 1) / STEPS * 1.6))
        pics["tick%03d" % (i + 1)] = p.done()
        p = Pen(150, RED, 1.5)
        k = (i + 1) / STEPS * 2
        p.part(CROSS[0], min(1, k)).part(CROSS[1], min(1, max(0.01, k - 1)))
        pics["cross%03d" % (i + 1)] = p.done()
    core = Image.open(os.path.join(HERE, "..", "plymouth", "noxen", "core.png")).convert("RGBA")
    core = core.crop(core.getbbox())
    for n, h in (("mark", 76), ("logo", 230)):
        pics[n] = core.resize((round(core.width * h / core.height), h), Image.LANCZOS)
    pics["main"] = bar(936, 132, 20, (236, 238, 244))
    pics["pill"] = bar(936, 132, 20, None, (74, 79, 94))
    pics["red"] = bar(936, 132, 20, (226, 62, 56))
    pics["bar_empty"] = Image.new("RGBA", (936, 8), (255, 255, 255, 28))
    pics["bar_full"] = Image.new("RGBA", (936, 8), (236, 238, 244, 255))
    for n, f in ICONS.items():
        p = Pen(60, SILVER, 1.45)
        f(p)
        pics["i_" + n] = p.done()
    for n, q in (("go", ((9, 5.4), (15.6, 12), (9, 18.6))), ("og", ((15, 5.4), (8.4, 12), (15, 18.6)))):
        pics[n] = Pen(34, (84, 90, 106), 1.9).line(*q).done()
    for n, im in pics.items():
        im.save(os.path.join(out, "nx_%s.png" % n), optimize=True)
    return sorted(pics)


def retint(png):
    """A picture of the base without its colour: silver"""
    im = Image.open(io.BytesIO(png)).convert("RGBA")
    h, z, v = im.convert("RGB").convert("HSV").split()
    n = Image.merge("HSV", (Image.new("L", im.size, 160), z.point(lambda x: x // 14), v.point(lambda x: min(255, x * 9 // 10)))).convert("RGB")
    out = Image.composite(n, im.convert("RGB"), z.point(lambda x: 255 if x > 60 else 0)).convert("RGBA")
    out.putalpha(im.getchannel("A"))
    b = io.BytesIO()
    out.save(b, "PNG", optimize=True)
    return b.getvalue()


if __name__ == "__main__":
    import sys
    print(len(draw(sys.argv[1])))

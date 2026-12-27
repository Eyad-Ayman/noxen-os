"""Draws the README's banner and the picture for posts from the website's own pictures.

    python tools/site/banner.py [FOLDER]     the post goes to FOLDER, if given
"""
import os
import sys

from PIL import Image, ImageDraw, ImageFilter, ImageFont

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..")
IMG = os.path.join(ROOT, "site", "img")
FONT = os.path.join(ROOT, "noxen-shell", "fonts", "Inter-%s.ttf")
FRAME = Image.open(f"{IMG}/tablet/frame.webp").convert("RGBA")


def font(weight, size):
    return ImageFont.truetype(FONT % weight, size)


def tablet(screen, height):
    im = Image.new("RGBA", FRAME.size)
    # where the glass is in the photograph, as in style.css
    w, h = FRAME.size
    im.paste(Image.open(f"{IMG}/{screen}.webp").convert("RGB").resize((round(w * .878), round(h * .8595)), Image.LANCZOS), (round(w * .062), round(h * .067)))
    im.alpha_composite(FRAME)
    return im.resize((round(height * w / h), height), Image.LANCZOS)


def mark(size):
    """the N of the logo, drawn four times larger and made small again"""
    k = size * 4 / 128
    im = Image.new("L", (size * 4, size * 4))
    d = ImageDraw.Draw(im)

    def curve(a, b, c, e):
        return [tuple((1 - t) ** 3 * a[i] + 3 * (1 - t) ** 2 * t * b[i] + 3 * (1 - t) * t * t * c[i] + t ** 3 * e[i] for i in (0, 1)) for t in (n / 60 for n in range(61))]

    pts = [(25, 92), (25, 36)] + curve((25, 36), (25, 25), (38, 21), (46, 30)) + curve((82, 91), (90, 103), (104, 98), (104, 85)) + [(104, 36)]
    r = 6.5 * k
    for (x1, y1), (x2, y2) in zip(pts, pts[1:]):
        n = max(1, int(max(abs(x2 - x1), abs(y2 - y1)) * k / 2))
        for i in range(n + 1):
            x, y = (x1 + (x2 - x1) * i / n) * k, (y1 + (y2 - y1) * i / n) * k
            d.ellipse((x - r, y - r, x + r, y + r), fill=255)
    return im.resize((size, size), Image.LANCZOS)


def back(w, h):
    im = Image.open(f"{IMG}/wall/crystal.webp").convert("RGB")
    k = max(w / im.width, h / im.height)
    im = im.resize((round(im.width * k) + 1, round(im.height * k) + 1), Image.LANCZOS)
    x, y = (im.width - w) // 2, (im.height - h) // 2
    im = im.crop((x, y, x + w, y + h)).convert("RGBA")
    # dark on the side of the words
    shade = Image.new("L", (w, 1))
    shade.putdata([round(225 * max(0, 1 - x / (w * .72)) ** .8 + 20) for x in range(w)])
    dark = Image.new("RGBA", (w, h), "#05060b")
    dark.putalpha(shade.resize((w, h)))
    im.alpha_composite(dark)
    return im


def put(im, screen, height, x, y):
    t = tablet(screen, height)
    shadow = Image.new("RGBA", im.size)
    a = Image.new("L", im.size)
    a.paste(t.getchannel("A"), (x, y + 24))
    shadow.putalpha(a.filter(ImageFilter.GaussianBlur(34)).point(lambda v: v * 3 // 4))
    im.alpha_composite(shadow)
    layer = Image.new("RGBA", im.size)
    layer.paste(t, (x, y))
    im.alpha_composite(layer)


def tight(d, x, y, text, f, less):
    """big letters stand closer together, as on the website; pairs keep their own distance"""
    for i, c in enumerate(text):
        d.text((x + d.textlength(text[:i + 1], f) - d.textlength(c, f) - i * less, y), c, "#ffffff", f, "la")


def words(im, x, y, big, lines, sub, foot):
    d = ImageDraw.Draw(im)
    m = round(big * .78)
    im.paste("#ffffff", (x - round(m * .14), y), mark(m))
    d.text((x + m + round(big * .06), y + m / 2), "NOXEN OS", "#ffffff", font("SemiBold", round(big * .44)), "lm")
    y += m + round(big * .52)
    for t in lines:
        tight(d, x - round(big * .06), y, t, font("SemiBold", big), big * .035)
        y += round(big * 1.1)
    y += round(big * .36)
    for t in sub:
        d.text((x, y), t, "#d3d7e4", font("Regular", round(big * .33)), "la")
        y += round(big * .49)
    y += round(big * .34)
    f = font("Medium", round(big * .29))
    w = d.textlength(foot, f)
    ph = round(big * .72)
    pw = round(w + big * .62)
    pill = Image.new("L", (pw * 4, ph * 4))
    ImageDraw.Draw(pill).rounded_rectangle((0, 0, pw * 4 - 1, ph * 4 - 1), ph * 2, fill=255)
    im.paste("#ffffff", (x, y), pill.resize((pw, ph), Image.LANCZOS))
    d.text((x + big * .31, y + ph / 2), foot, "#0a0b11", f, "lm")


SUB = ["Its own interface, Android apps and recovery.", "For now on the Galaxy Tab A 10.1, SM-T585."]
SITE = "eyad-ayman.github.io/noxen-os"

b = back(1600, 640)
put(b, "screen/store", 760, 1230, 130)
put(b, "rec/home", 760, 760, 130)
put(b, "look/crystal", 860, 958, 50)
words(b, 84, 84, 78, ["A system for", "every device."], SUB, SITE)
b.convert("RGB").save(f"{IMG}/banner.jpg", quality=90)

if len(sys.argv) > 1:
    p = back(1600, 1200)
    put(p, "screen/store", 1000, 1130, 250)
    put(p, "rec/home", 1000, 640, 250)
    put(p, "look/crystal", 1130, 820, 110)
    words(p, 84, 250, 84, ["A system", "for every", "device."], ["The new website", "is live."], SITE)
    p.convert("RGB").save(os.path.join(sys.argv[1], "noxen-telegram.jpg"), quality=92)

#!/usr/bin/env python3
"""The icons and the desktop files of the web apps (own drawings, no brand's logo).

    make-icons.py OUT_DIR [PROGRAM_PATH [ICON_DIR]]
"""
import math
import os
import re
import sys
from PIL import Image, ImageChops, ImageDraw, ImageFilter

HERE = os.path.dirname(os.path.abspath(__file__))
S = 1024
SITES = re.findall(r'\{ "(\w+)", "([^"]+)", "[^"]+", "[^"]+", \w+, "(#\w+)", "(#\w+)" \}', open(os.path.join(HERE, "noxen-app.c"), encoding="utf-8").read())
NOTE = {"instagram": "Photos and stories", "facebook": "Friends and groups", "messenger": "Chat with Facebook friends", "whatsapp": "Chats, linked to your phone",
        "telegram": "Chats and channels", "x": "What is happening now", "tiktok": "Short videos", "reddit": "Communities", "pinterest": "Ideas to keep"}


def rgb(h):
    return tuple(int(h[i:i + 2], 16) for i in (1, 3, 5))


def squircle():
    m = Image.new("L", (S, S), 0)
    c, r, n = S / 2, S / 2 - 8, 5.0
    pts = []
    for i in range(720):
        t = i * math.pi / 360
        x, y = math.cos(t), math.sin(t)
        pts.append((c + r * math.copysign(abs(x) ** (2 / n), x), c + r * math.copysign(abs(y) ** (2 / n), y)))
    ImageDraw.Draw(m).polygon(pts, fill=255)
    return m


def plate(a, b):
    a, b = rgb(a), rgb(b)
    g = Image.new("RGB", (64, 64))
    g.putdata([tuple(int(a[k] + (b[k] - a[k]) * min(1, max(0, (x * .55 + y) / 97))) for k in range(3)) for y in range(64) for x in range(64)])
    p = g.resize((S, S), Image.BICUBIC)
    # light from above, quiet
    top = Image.new("L", (S, S), 0)
    ImageDraw.Draw(top).ellipse((-S * .3, -S * .75, S * 1.3, S * .42), fill=34)
    return Image.composite(Image.new("RGB", (S, S), "white"), p, top.filter(ImageFilter.GaussianBlur(60)))


def line(d, pts, w, fill=255):
    d.line(pts, fill=fill, width=w, joint="curve")
    for x, y in pts:
        d.ellipse((x - w / 2, y - w / 2, x + w / 2, y + w / 2), fill=fill)


def bubble(d, box, r=150, tail=True):
    d.rounded_rectangle(box, r, fill=255)
    if tail:
        d.polygon([(box[0] + 70, box[3] - 120), (box[0] + 30, box[3] + 96), (box[0] + 260, box[3] - 20)], fill=255)


def glyph(name):
    m = Image.new("L", (S, S), 0)
    d = ImageDraw.Draw(m)
    if name == "instagram":        # a lens
        d.ellipse((252, 252, 772, 772), fill=255)
        d.ellipse((318, 318, 706, 706), fill=0)
        d.ellipse((392, 392, 632, 632), fill=255)
        d.ellipse((438, 438, 508, 508), fill=0)
    elif name == "facebook":       # two friends
        d.ellipse((560, 300, 730, 470), fill=170)
        d.pieslice((500, 510, 830, 900), 180, 360, fill=170)
        d.ellipse((300, 262, 528, 490), fill=255)
        d.pieslice((196, 540, 632, 1010), 180, 360, fill=255)
    elif name == "messenger":      # a wave in a bubble
        bubble(d, (222, 256, 802, 700), 210)
        line(d, [(352 + i * 8, 478 - 62 * math.sin(i * math.pi / 20)) for i in range(41)], 50, 0)
    elif name == "whatsapp":       # two ticks in a bubble
        bubble(d, (222, 256, 802, 700), 210)
        line(d, [(338, 490), (424, 572), (566, 398)], 48, 0)
        line(d, [(520, 566), (532, 574), (690, 398)], 48, 0)
    elif name == "telegram":       # a paper plane
        d.polygon([(214, 500), (806, 250), (700, 780), (494, 632)], fill=255)
        d.polygon([(214, 500), (806, 250), (430, 590)], fill=255)
        d.polygon([(430, 590), (806, 250), (494, 632), (452, 792)], fill=165)
    elif name == "x":              # a hash
        for a in ([(430, 270), (360, 754)], [(664, 270), (594, 754)], [(276, 420), (766, 420)], [(258, 606), (748, 606)]):
            line(d, a, 62)
    elif name == "tiktok":         # a note
        d.ellipse((290, 570, 530, 770), fill=255)
        d.rectangle((466, 262, 530, 672), fill=255)
        d.polygon([(466, 250), (530, 250), (740, 382), (740, 500), (530, 400)], fill=255)
    elif name == "reddit":         # up and down
        d.polygon([(392, 262), (560, 470), (452, 470), (452, 742), (332, 742), (332, 470), (224, 470)], fill=255)
        d.polygon([(632, 782), (464, 574), (572, 574), (572, 302), (692, 302), (692, 574), (800, 574)], fill=170)
    elif name == "pinterest":      # a pin
        d.rounded_rectangle((370, 236, 654, 306), 34, fill=255)
        d.polygon([(424, 300), (600, 300), (622, 520), (402, 520)], fill=255)
        d.rounded_rectangle((306, 506, 718, 584), 38, fill=255)
        d.polygon([(484, 580), (540, 580), (512, 806)], fill=255)
    return m


def main():
    out = sys.argv[1]
    prog = sys.argv[2] if len(sys.argv) > 2 else "/usr/bin/noxen-app"
    icons = sys.argv[3] if len(sys.argv) > 3 else "/usr/share/noxen/apps"
    os.makedirs(out, exist_ok=True)
    sq = squircle()
    for sid, name, a, b in SITES:
        p = plate(a, b)
        g = glyph(sid)
        # a soft fall of the drawing on its plate
        sh = ImageChops.offset(g, 0, 16).filter(ImageFilter.GaussianBlur(22)).point(lambda v: int(v * .30))
        p = Image.composite(Image.new("RGB", (S, S), tuple(c // 3 for c in rgb(b))), p, sh)
        p = Image.composite(Image.new("RGB", (S, S), "white"), p, g)
        p.putalpha(sq)
        p.resize((256, 256), Image.LANCZOS).save(os.path.join(out, sid + ".png"), optimize=True)
        with open(os.path.join(out, f"app.noxen.{sid}.desktop"), "w", newline="\n") as f:
            f.write(f"[Desktop Entry]\nType=Application\nName={name}\nComment={NOTE[sid]}\nExec={prog} {sid}\nIcon={icons}/{sid}.png\n"
                    f"StartupWMClass=app.noxen.{sid}\nCategories=Network;\nTerminal=false\n")
    print(len(SITES), "apps")


main()

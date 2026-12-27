"""Draws the pages on the PC and checks them: every word there, every picture
there, every page that is gone to there, no line wider than its place.

    preview.py ART FONTS ARABIC.ttf OUT [BASE_TWRES]
"""
import os
import re
import sys
import xml.etree.ElementTree as ET

from PIL import Image, ImageDraw, ImageFont

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import pages
import words

ART, FONTS, ARABIC, OUT = sys.argv[1:5]
BASE = sys.argv[5] if len(sys.argv) > 5 else None
ROOT = ET.fromstring(pages.xml())
SIZE = {f.get("name"): (f.get("filename"), int(f.get("size"))) for f in ROOT.iter("font") if f.get("name")}
PAGES = {p.get("name"): p for p in ROOT.iter("page")}
bad = []


def font(n, lang):
    f, s = SIZE[n]
    if n == "nx_both":
        return ImageFont.truetype(ARABIC, s)
    if lang == "ar" and n not in LATIN:
        return ImageFont.truetype(ARABIC, arabic_size(s))
    return ImageFont.truetype(os.path.join(FONTS, f), s)


LATIN = pages.LATIN
arabic_size = lambda s: round(s * 0.92)


def show(name, lang, var, files):
    w = words.strings(lang)

    def fill(t):
        for _ in range(3):
            t = re.sub(r"\{@(\w+)\}", lambda m: w.get(m[1], "<%s>" % m[1]), t)
            t = re.sub(r"%(\w+)%", lambda m: str(var.get(m[1], "<%s>" % m[1])), t)
        return t

    def holds(e):
        for c in e.findall("condition"):
            a, b, no = c.get("var1"), c.get("var2"), c.get("op") == "!="
            is_ = b in files if a == "fileexists" else (lang if a == "tw_language" else var.get(a, "")) == b
            if is_ == no:
                return False
        return True

    im = Image.new("RGBA", (pages.W, pages.H), pages.BG)
    d = ImageDraw.Draw(im)
    for e in PAGES[name]:
        if not holds(e):
            continue
        p = e.find("placement")
        if e.tag == "fill":
            q = [int(fill(p.get(k))) for k in "xywh"]
            c = e.get("color")
            f = Image.new("RGBA", (q[2], q[3]), c)
            im.alpha_composite(f, (q[0], q[1]))
        elif e.tag == "animation" or e.tag in ("image", "button") and e.find("image") is not None:
            r = e.find("image").get("resource") if e.tag != "animation" else e.find("resource").get("name") + ("016" if e.find("loop") is None else "006")
            f = os.path.join(ART, r + ".png")
            if not os.path.exists(f):
                bad.append("%s: no picture %s" % (name, r))
                continue
            g = Image.open(f).convert("RGBA")
            x, y = int(p.get("x")), int(p.get("y"))
            if e.tag == "button" and (int(p.get("w")), int(p.get("h"))) != g.size:
                bad.append("%s: %s is %s" % (name, r, g.size))
            at = p.get("placement", "0")
            x -= g.width // 2 if at in ("4", "5") else 0
            y -= g.height // 2 if at == "4" else 0
            im.alpha_composite(g, (max(x, 0), max(y, 0)))
        elif e.tag == "text":
            t = fill(e.find("text").text or "")
            if "<" in t:
                bad.append("%s: %s" % (name, t))
            f = font(e.find("font").get("resource"), lang)
            x, y = int(p.get("x")), int(p.get("y"))
            n = f.getlength(t)
            side = p.get("placement")
            room = {"0": pages.W - x, "1": x}.get(side, 2 * min(x, pages.W - x)) - 40
            box = [q for b in PAGES[name].iter("button") if holds(b) for q in [b.find("placement")] if int(q.get("x")) <= x <= int(q.get("x")) + int(q.get("w")) and int(q.get("y")) <= y <= int(q.get("y")) + int(q.get("h"))]
            if box:
                a, w_ = int(box[-1].get("x")), int(box[-1].get("w"))
                # a row's arrow stands at its end
                end = 110 if w_ == 1080 else 20
                room = {"0": a + w_ - x - end, "1": x - a - end}.get(side, w_ - 30)
            if n > room:
                bad.append("%s %s: %d > %d: %s" % (lang, name, n, room, ascii(t) if lang == "ar" else t))
            d.text((x - {"0": 0, "1": n}.get(side, n / 2), y), t, e.find("font").get("color"), f)
    return im.convert("RGB")


known = set(PAGES)
if BASE:
    for r, _, fs in os.walk(BASE):
        for f in fs:
            if f.endswith(".xml"):
                known |= set(re.findall(r'page name="(\w+)"', open(os.path.join(r, f), encoding="utf-8-sig", errors="replace").read()))
    for a in ROOT.iter("action"):
        t = a.text or ""
        if a.get("function") in ("page", "overlay") and "%" not in t and t and t not in known:
            bad.append("goes to %s, which is not there" % t)
        if t.startswith(("nx_back=", "tw_clear_destination=")) and t.split("=")[1] not in known:
            bad.append("goes to %s" % t)
for l in ("en", "ar"):
    miss = set(re.findall(r"\{@(nx_\w+)\}", pages.xml())) - set(words.strings(l))
    bad += ["no words for %s" % m for m in sorted(miss)]

H = pages.HOME
sheet = []
base = {"nx_do": "", "nx_t": "{@nx_r_all}", "nx_1": "{@nx_r_all_a}", "nx_2": "{@nx_r_all_b}", "nx_danger": "1", "nx_back": "nx_home", "tw_operation_status": "0", "tw_operation_state": "0",
        "nx_v_ver": "1.0.0", "nx_v_kernel": "7.3.11-noxen", "nx_v_free": "14.2 GB", "nx_v_all": "25 GB", "nx_v_bar": 120, "nx_v_snap": "2026-12-25_14-30", "nx_v_job": "snapshot ok 2026-12-25_14:30", "nx_v_tries": "0", "nx_v_owner": "+20 100 000 0000", "tw_battery": "86%",
        **{"nx_k%d" % i: str(int(i % 4 == 1)) for i in range(1, 61)}}
fine = {H + "is.system", H + "is.snapshot", H + "is.owner"}
# every line the engine says has its Arabic
import messages
eng = open(os.path.join(os.path.dirname(os.path.abspath(__file__)), "overlay", "sbin", "nx"), encoding="utf-8").read()
have = {re.sub(r"\W+", " ", a.replace("*", " ")).split().__repr__() for a, _ in messages.table()}
for m in re.finditer(r'(?:say|bad|order [a-z-]+|check) "((?:\$\([^()]*(?:\([^()]*(?:\([^()]*\))*[^()]*\)[^()]*)*\)|[^"])*)"', eng):
    t = re.sub(r"\$\(.*?\)+(?=[ %.,]|$)|\$\{[^}]*\}|\$\w+", " ", m[1])
    t = re.sub(r"^\s*[-+!] ", "", t).strip()
    if t and ")" not in t and not t.startswith(("nx:", "/", "0%", ":", "Kept: ")) and re.sub(r"\W+", " ", t).split().__repr__() not in have:
        bad.append("no Arabic for: " + t)
messages.file(sys.argv[3])
for e in ROOT.iter("action"):
    if e.find("touch") is not None and e.find("condition") is not None:
        bad.append("an <action> with a touch and a condition runs by itself")
for l in ("en", "ar"):
    row = [show(n, l, base, fine) for n in ("nx_home", "nx_snaps", "nx_care", "nx_tools", "nx_load", "nx_ask", "nx_run", "nx_done")]
    for n in PAGES:
        show(n, l, base, fine)
        show(n, l, base, set())
    # each question, for the length of its words
    for b in ROOT.iter("button"):
        s = dict((a.text or "=").split("=", 1) for a in b.iter("action") if a.get("function") == "set")
        if "nx_do" in s:
            show("nx_ask", l, dict(base, **s), fine)
            show("nx_run", l, dict(base, **s), fine)
    show("nx_done", l, dict(base, tw_operation_status="1"), fine)
    row[-1 if l == "en" else -2] = show("nx_home", l, base, {H + "is.loop"})
    show("nx_home", l, base, {H + "is.nosystem"})
    sheet.append(row)
z = 0.34
w, h = int(pages.W * z), int(pages.H * z)
out = Image.new("RGB", (4 * (w + 14) + 14, 4 * (h + 14) + 14), "#2A2C36")
for i, im in enumerate(sheet[0] + sheet[1]):
    out.paste(im.resize((w, h), Image.LANCZOS), (14 + i % 4 * (w + 14), 14 + i // 4 * (h + 14)))
out.save(OUT)
print("\n".join(sorted(set(bad))) or "all pages are fine: %d" % len(PAGES))
sys.exit(bool(bad))

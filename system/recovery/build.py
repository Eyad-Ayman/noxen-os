#!/usr/bin/env python3
"""NOXEN Recovery: the recovery programs of the base image with NOXEN's own pages.

    build.py BASE.img TOOLS DejaVuSans.ttf OUT.img [ART] [NXUI]

BASE   the recovery image of this tablet (never kept in this repository)
TOOLS  a folder with e2fsck, tune2fs, debugfs, resize2fs, the musl loader and
       their libraries, as Alpine ships them for aarch64
NXUI   our interface, compiled by ui/make.sh, with ui.bin next to it
ART    the pictures, when they were drawn before (Pillow is needed either way) (draw_art.py needs Pillow)

The base's kernel, device tree and programs stay byte for byte as they are.
"""
import hashlib
import lzma
import os
import re
import struct
import sys

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, HERE)
import messages
import pages
import words

LIMIT = 39845888  # the RECOVERY partition
TAIL = b"SEANDROIDENFORCE"
TOOLS = ["e2fsck", "tune2fs", "debugfs", "resize2fs", "ld-musl-aarch64.so.1", "libext2fs.so.2", "libcom_err.so.2", "libblkid.so.1",
         "libuuid.so.1", "libe2p.so.2", "libeconf.so.0", "libss.so.2"]


def parts(b):
    """kernel, ramdisk, second, device tree of an Android image, version 0"""
    assert b[:8] == b"ANDROID!", "not an Android image"
    f = struct.unpack("<10I", b[8:48])
    page = f[7]
    at, out = page, []
    for n in (f[0], f[2], f[4], f[8]):
        out.append(b[at:at + n])
        at += (n + page - 1) // page * page
    return page, f, out


def image(base, ramdisk):
    page, f, (k, _, s, dt) = parts(base)
    h = bytearray(base[:page])
    struct.pack_into("<I", h, 16, len(ramdisk))
    d = hashlib.sha1()
    for x in (k, ramdisk, s) + ((dt,) if dt else ()):
        d.update(x)
        d.update(struct.pack("<I", len(x)))
    h[576:608] = d.digest().ljust(32, b"\0")
    out = bytes(h)
    for x in (k, ramdisk, s, dt):
        out += x + b"\0" * (-len(x) % page)
    return out + TAIL


def read_cpio(b):
    at, out = 0, []
    while True:
        assert b[at:at + 6] in (b"070701", b"070702"), "not a cpio archive"
        f = [int(b[at + 6 + i * 8:at + 14 + i * 8], 16) for i in range(13)]
        name = b[at + 110:at + 110 + f[11] - 1].decode()
        d = (at + 110 + f[11] + 3) // 4 * 4
        if name == "TRAILER!!!":
            return out
        out.append([name, f, b[d:d + f[6]]])
        at = (d + f[6] + 3) // 4 * 4


def write_cpio(entries):
    out = bytearray()
    for name, f, data in entries + [["TRAILER!!!", [0, 0, 0, 0, 1] + [0] * 8, b""]]:
        f = list(f)
        f[6], f[11], f[12] = len(data), len(name.encode()) + 1, 0
        out += b"070701" + b"".join(b"%08X" % x for x in f) + name.encode() + b"\0"
        out += b"\0" * (-len(out) % 4) + data
        out += b"\0" * (-len(out) % 4)
    return bytes(out + b"\0" * (-len(out) % 512))


def change(text, old, new, n=1):
    assert text.count(old) == n, "the base is another one: %r" % old
    return text.replace(old, new)


def language(xml, lang):
    s = "".join('\n\t\t<string name="%s">%s</string>' % (k, v.replace("&", "&amp;")) for k, v in words.strings(lang).items())
    if lang == "ar":
        # the recovery's own fonts have no Arabic
        s += "".join('\n\t\t<resource name="%s" type="fontoverride" filename="DejaVuSans.ttf" scale="92"/>' % n for n, _, z in pages.FONTS if n not in pages.LATIN)
    return change(xml, "</resources>", s + "\n\t</resources>")


def words_of(m):
    """One text of a program with our name in it, as long as it was: a program
    may know how long its texts are"""
    t = m[0]
    if b" " not in t and t != b"OrangeFox":
        return t
    n = re.sub(rb"https://[a-z./]*orangefox[a-z./]*|https://t\\.me/OrangeFox[A-Za-z]*", b"-", t)
    n = n.replace(b"OrangeFox Recovery", b"NOXEN Recovery").replace(b"OrangeFox", b"NOXEN")
    end = b"\n" if n.endswith(b"\n") else b""
    return n[:len(n) - len(end)].ljust(len(t) - len(end)) + end


# what of the base's own pages, pictures, letters and extras stays
STAY = re.compile(r"twres(/(twrp|pages|images|fonts|languages|licences\.txt|ui\.xml|splash\.xml|images/Noxen(/.*)?|pages/noxen(-values)?\.xml|languages/(en|ar)\.xml"
                  r"|fonts/(GoogleSans-(Medium|Regular)|FiraCode-Regular|DejaVuSans)\.ttf))?$")
# the same length everywhere, so that programs, their settings and scripts still find each other
NAMES = [(b"/sbin/foxstart.sh", b"/sbin/nx_start.sh"), (b"/etc/fox.cfg", b"/etc/nox.cfg"), (b"orangefox", b"noxenrcvr"), (b"/FoxFiles", b"/NoxFiles"), (b"/FFiles", b"/NFiles")]


def dress(have, put):
    """Nothing of the base is shown: its pages, pictures, letters, languages and
    extras are left out, its programs say our name. Whose code it is stands in
    licences.txt, as the licence asks"""
    credits = b"\n\n".join(have[n][2] for n in ("twres/credits.txt", "twres/translators.txt") if n in have)
    head = b"\n".join(l for l in have["sbin/foxstart.sh"][2].split(b"\n")[:26] if l.startswith(b"#"))
    put("twres/licences.txt", open(os.path.join(HERE, "LICENCES.txt"), "rb").read() + b"\n\nFrom the base, as it came:\n\n" + credits + b"\n\n" + head + b"\n")
    for n in list(have):
        if n.startswith("twres/") and not STAY.match(n) or n.startswith("FFiles/") or n in ("ramdisk-files.sha256sum", "ramdisk-files.txt", "sbin/findmiui.sh", "sbin/fox_list_apps", "sbin/mmgui", "sbin/nano"):
            have.pop(n)[0] = None
    # it looked for Android and Xiaomi systems; here there is one system and /sbin/nx knows it
    put("sbin/foxstart.sh", b"#!/sbin/sh\n# NOXEN Recovery, GPLv3: the program runs this once at its start\n[ -e /etc/orangefox.cfg ] && exit 0\necho KERNEL=$(uname -r) > /etc/orangefox.cfg\nsetprop orangefox.postinit.status 1\nexit 0\n")
    for n in list(have):
        d = have[n][2]
        if n.endswith((".png", ".ttf")) or n == "twres/licences.txt" or have[n][1][1] >> 12 != 8:
            continue
        was = len(d)
        elf = d[:4] == b"\x7fELF"
        if elf and b"Fox" in d:
            d = re.sub(rb"[\x09\x0a\x20-\x7e]*OrangeFox[\x09\x0a\x20-\x7e]*(?=\0)", words_of, d)
        d = re.sub(rb"/Fox(?=\b)", b"/NOX", d)
        if n.startswith("twres/languages/"):
            d = re.sub(rb"OrangeFox( Recovery)?|TWRP( Recovery)?", b"NOXEN Recovery", d.replace(b"https://app.orangefox.tech", b"github.com/eyad-ayman/noxen-os"))
        elif not elf and n != "sbin/nx":
            d = b"\n".join(l if l.lstrip().startswith(b"#") and b"opyright" in l else l.replace(b"OrangeFox", b"NOXEN") for l in d.split(b"\n"))
        for a, c in NAMES:
            d = d.replace(a, c)
        if elf:
            d = d.replace(b"OrangeFox", b"NOXENRcvr")
        assert not elf or len(d) == was, n
        if d != have[n][2]:
            put(n, d)
    for a, c in (("sbin/foxstart.sh", "sbin/nx_start.sh"), ("etc/fox.cfg", "etc/nox.cfg"), ("FFiles", "NFiles")):
        if a in have:
            e = have.pop(a)
            e[0] = c
            have[c] = e


def main():
    base = open(sys.argv[1], "rb").read()
    tools, font, out = sys.argv[2:5]
    art = sys.argv[5] if len(sys.argv) > 5 else None
    import draw_art  # needs Pillow
    if not art:
        import tempfile

        art = tempfile.mkdtemp()
        draw_art.draw(art)
    page, f, (k, rd, s, dt) = parts(base)
    # the image goes by this only when its own pieces come out the same
    assert image(base, rd) == base[:len(image(base, rd))], "this base would not be rebuilt as it is"
    entries = read_cpio(lzma.decompress(rd))
    have = {e[0]: e for e in entries}
    ino = max(e[1][0] for e in entries)

    was = {e[0]: e[1][1] for e in entries}

    def put(name, data, mode=None, kind=0o100000):
        """A file that is there keeps its mode: a program must stay one"""
        nonlocal ino
        if name in have:
            have[name][2] = data
            if mode is not None:
                have[name][1][1] = kind | mode
            return
        mode = 0o644 if mode is None else mode
        up = os.path.dirname(name)
        if up and up not in have:
            put(up, b"", 0o755, 0o040000)
        ino += 1
        e = [name, [ino, kind | mode, 0, 0, 2 if kind == 0o040000 else 1, 0, len(data), 0, 0, 0, 0, 0, 0], data]
        have[name] = e
        entries.append(e)

    get = lambda n: have[n][2].decode("utf-8-sig")
    for n in ("nx", "runatboot.sh"):
        assert n == "nx" or "sbin/" + n not in have, "the base has its own " + n
        put("sbin/" + n, open(os.path.join(HERE, "overlay", "sbin", n), "rb").read().replace(b"\r\n", b"\n"), 0o755)
    for n in TOOLS:
        put("sbin/nxd/" + n, open(os.path.join(tools, n), "rb").read(), 0o755)
    put("twres/fonts/DejaVuSans.ttf", open(font, "rb").read())
    frames = [f[:-4] for f in sorted(os.listdir(art)) if f[:-7] in pages.MOVES]
    for n in pages.IMAGES + frames:
        put("twres/images/Noxen/%s.png" % n, open(os.path.join(art, n + ".png"), "rb").read())
    put("twres/pages/noxen.xml", pages.xml().encode())
    put("twres/pages/noxen-values.xml", pages.values().encode())
    put("twres/splash.xml", pages.splash().encode())

    put("twres/ui.xml", pages.ui().encode())
    en = get("twres/languages/en.xml")
    put("twres/languages/en.xml", language(en, "en").encode())
    put("twres/languages/ar.xml", language('<?xml version="1.0"?>\n<language>\n\t<display>Arabic</display>\n\n\t<resources>\n\t</resources>\n</language>\n', "ar").encode())

    put("sbin/nxd/messages.ar", messages.file(sys.argv[3]).encode())
    if len(sys.argv) > 6:
        import base64

        ui = sys.argv[6]
        put("sbin/nxui", open(ui, "rb").read(), 0o755)
        put("sbin/nxd/version", open(os.path.join(HERE, "..", "..", "RELEASE"), "rb").read().strip() + b"\n")
        put("sbin/nxd/ui.bin", open(os.path.join(os.path.dirname(ui), "ui.bin"), "rb").read())
        put("sbin/nxgo", open(os.path.join(HERE, "overlay", "sbin", "nxgo"), "rb").read().replace(b"\r\n", b"\n"), 0o755)
        pem = open(os.path.join(HERE, "..", "..", "keys", "noxen-os.rsa.pub")).read()
        put("sbin/nxd/noxen.der", base64.b64decode("".join(l for l in pem.split("\n") if "-" not in l)))
        put("init.recovery.service.rc", change(get("init.recovery.service.rc"), "service recovery /sbin/recovery", "service recovery /sbin/nxgo").encode())
    dress(have, put)
    entries[:] = [e for e in entries if e[0]]
    left = sorted(e[0] for e in entries if e[0] != "twres/licences.txt" and (re.search(r"fox", e[0], re.I) or re.search(rb"orange ?fox", e[2], re.I)))
    print("the base's name is still in:", ", ".join(left) or "nothing")
    lost = ["%s %o, was %o" % (e[0], e[1][1], was[e[0]]) for e in entries if e[0] in was and e[1][1] != was[e[0]]]
    assert not lost, "modes changed, it would not start: " + "; ".join(lost)
    for n in ("init", "sbin/recovery", "sbin/nx") + (("sbin/nxgo", "sbin/nxui") if "sbin/nxui" in have else ()) + ("sbin/runatboot.sh",):
        assert have[n][1][1] & 0o111 or have[n][1][1] >> 12 == 0o12, n + " cannot be run"
    c = write_cpio(entries)
    assert [e[0] for e in read_cpio(c)] == [e[0] for e in entries]
    z = lzma.compress(c, lzma.FORMAT_ALONE, filters=[{"id": lzma.FILTER_LZMA1, "dict_size": 8 << 20, "lc": 3, "lp": 0, "pb": 2, "preset": 9}])
    im = image(base, z)
    assert len(im) <= LIMIT, "%d bytes too many" % (len(im) - LIMIT)
    p2, f2, (k2, z2, s2, dt2) = parts(im)
    assert (k2, s2, dt2) == (k, s, dt) and lzma.decompress(z2) == c
    open(out, "wb").write(im)
    print("%s: %.1f MB of %.1f MB, sha256 %s" % (os.path.basename(out), len(im) / 1e6, LIMIT / 1e6, hashlib.sha256(im).hexdigest()))


if __name__ == "__main__":
    main()

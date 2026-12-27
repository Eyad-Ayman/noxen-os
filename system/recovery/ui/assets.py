"""Letters, pictures and words of the recovery's own interface, in one file.

    assets.py ART FONTS ARABIC.ttf OUT.bin

Everything is drawn here once, on the PC: on the tablet a letter is only copied.
"""
import os
import re
import struct
import sys

from PIL import Image, ImageFont

sys.dont_write_bytecode = True
HERE = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.dirname(HERE))
import words

# the order is the one of the F_ names in nxui.c; sizes for 1200 x 1920
FONTS = [("GoogleSans-Medium", 124), ("GoogleSans-Medium", 70), ("GoogleSans-Medium", 45), ("GoogleSans-Regular", 42), ("GoogleSans-Regular", 34), ("GoogleSans-Regular", 30), ("FiraCode-Regular", 28), ("FiraCode-Regular", 33)]
MORE = {
    "nx_other_name": ("\uFEC9", "EN"),
    "u_safe": ("Volume up while it opens: the plain recovery", ""),
    "u_other": ("The system and this recovery are of two versions", "السيستم والريكفري من نسختين مختلفتين"),
    "u_lang": ("Language", "اللغة"), "u_lang2": ("English", "العربي"),
    "u_bright": ("Brightness", "الإضاءة"),
    "u_push1": ("Connect the cable, then write on the computer:", "وصل الكابل واكتب على الكمبيوتر"),
    "u_push2": ("Waiting for the file", "مستني الملف"),
    "u_push3": ("It is offered here once all of it arrived", "هيظهر هنا أول ما يوصل كله"),
    "u_pc2": ("With a cable and adb push", "بالكابل وأمر adb push"),
    "u_empty": ("Nothing here", "مفيش حاجة هنا"),
    "u_up": ("Up", "لفوق"),
    "u_copyall": ("Copy the start partitions", "احفظ أقسام الإقلاع"),
    "u_copyall2": ("BOOT, RECOVERY, PARAM and EFS, to your files", "BOOT وRECOVERY وPARAM وEFS في ملفاتك"),
    "u_copyall_a": ("Keeps them as files in NOXEN-copies.", "بيحفظهم ملفات في NOXEN-copies"),
    "u_copyall_b": ("Nothing on the tablet is changed.", "مش هيغير حاجة على التابلت"),
    "u_copyold": ("Bring one back", "رجع واحد منهم"),
    "u_copyold2": ("Touch its file, then 'Write this image'", "المس الملف وبعدين اختار الكتابة"),
    "u_toboot": ("To BOOT: the kernel", "على BOOT: الكيرنل"),
    "u_torec": ("To RECOVERY: this place", "على RECOVERY: المكان ده"),
    "u_w_a": ("What is there now is written over,", "اللي موجود دلوقتي هيتكتب فوقه"),
    "u_w_b": ("then read back and compared.", "وبعدين بيتقرا ويتقارن"),
    "u_wrong": ("Not this one", "مش هو ده"),
    "u_int": ("Internal", "الداخلي"),
    "u_signed": ("Sealed by NOXEN, checked before it writes", "مختوم من NOXEN وبيتراجع قبل الكتابة"),
    "u_unsigned": ("Not sealed by NOXEN", "مش مختوم من NOXEN"),
    "u_all": ("All of the files", "كل الملفات"),
    "u_min": ("minutes", "دقايق"),
    "u_hold": ("Leave the tablet alone for some minutes", "سيب التابلت كام دقيقة"),
}
SIGNS = "‹›…✓✕■□•←→↑↓–—“”‘’⌫"


def charset(mono):
    c = set(range(33, 127)) | set(range(0xA1, 0x100)) | {ord(x) for x in SIGNS} | {32, 0x60C}
    for w in list(words.WORDS.values()) + list(MORE.values()):
        c |= {ord(x) for x in words.drawn(w[1])}
    c |= set(range(0xFE80, 0xFEFD))
    c |= {ord(x) for x in words.LAM_ALEF.values() if isinstance(x, str)}
    if mono:
        c |= set(range(0x2500, 0x25A0))
    return sorted(c)


def pack(files, arabic, i):
    name, size = FONTS[i]
    main = ImageFont.truetype(os.path.join(files, name + ".ttf"), size)
    other = ImageFont.truetype(arabic, round(size * 0.92))
    has = cmap(os.path.join(files, name + ".ttf"))
    recs, data = [], b""
    for cp in charset(name.startswith("Fira")):
        f = main if cp in has else other
        m, (x, y) = f.getmask2(chr(cp), "L", anchor="ls")
        w, h = m.size
        recs.append(struct.pack("<IhhhHHHI", cp, round(f.getlength(chr(cp)) * 64) if f.getlength(chr(cp)) * 64 < 32000 else 32000, x, y, w, h, 0, len(data)))
        data += bytes(m)
    asc, desc = main.getmetrics()
    return struct.pack("<HHHH", len(recs), size, asc, desc) + b"".join(recs) + data


def cmap(path):
    """Which signs a font has"""
    b = open(path, "rb").read()
    n = struct.unpack(">H", b[4:6])[0]
    at = {b[12 + i * 16:16 + i * 16]: struct.unpack(">I", b[20 + i * 16:24 + i * 16])[0] for i in range(n)}[b"cmap"]
    out = set()
    for i in range(struct.unpack(">H", b[at + 2:at + 4])[0]):
        o = at + struct.unpack(">I", b[at + 8 + i * 8:at + 12 + i * 8])[0]
        k = struct.unpack(">H", b[o:o + 2])[0]
        if k == 12:
            for j in range(struct.unpack(">I", b[o + 12:o + 16])[0]):
                s, e, g = struct.unpack(">III", b[o + 16 + j * 12:o + 28 + j * 12])
                out |= set(range(s, min(e, 0xFFFF) + 1))
        elif k == 4:
            c = struct.unpack(">H", b[o + 6:o + 8])[0] // 2
            for j in range(c):
                e = struct.unpack(">H", b[o + 14 + j * 2:o + 16 + j * 2])[0]
                s = struct.unpack(">H", b[o + 16 + c * 2 + j * 2:o + 18 + c * 2 + j * 2])[0]
                if s != 0xFFFF:
                    out |= set(range(s, e + 1))
    return out


def main():
    art, fonts, arabic, out = sys.argv[1:5]
    blobs = [pack(fonts, arabic, i) for i in range(len(FONTS))]
    pics = []
    for f in sorted(os.listdir(art)):
        m = re.match(r"nx_(i_\w+|go|og|mark|logo)\.png$", f)
        if not m or f == "nx_i_on.png" or f == "nx_i_off.png":
            continue
        im = Image.open(os.path.join(art, f)).convert("RGBA")
        im = im.resize((round(im.width * 1200 / 1080), round(im.height * 1200 / 1080)), Image.LANCZOS)
        flat = m[1].startswith("i_") or m[1] in ("go", "og")
        px = im.getchannel("A").tobytes() if flat else im.tobytes("raw", "BGRA")
        pics.append((m[1], im.width, im.height, 1 if flat else 4, px))
    text = {k: (v[0], words.drawn(v[1])) for k, v in {**words.WORDS, **MORE}.items()}
    b = bytearray(b"NXUI" + struct.pack("<III", len(blobs), len(pics), len(text)))
    head = len(b) + 4 * len(blobs) + 32 * len(pics) + 40 * len(text)
    index, body = b"", b""

    def add(x):
        nonlocal body
        body += b"\0" * (-(head + len(body)) % 8)
        at = head + len(body)
        body += x
        return at

    for x in blobs:
        index += struct.pack("<I", add(x))
    for n, w, h, k, px in pics:
        index += struct.pack("<16sHHII4x", n.encode(), w, h, k, add(px))
    for k, (e, a) in sorted(text.items()):
        index += struct.pack("<32sII", k.encode(), add(e.encode() + b"\0"), add(a.encode() + b"\0"))
    assert len(b) + len(index) == head
    open(out, "wb").write(b + index + body)
    print("interface: %d letters' sizes, %d pictures, %d texts, %d KB" % (len(blobs), len(pics), len(text), (head + len(body)) // 1024))


if __name__ == "__main__":
    main()

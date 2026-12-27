#!/usr/bin/python3
"""Letters of the charging screen, drawn once from Inter (OFL) into
offcharge-letters.bin, so that the program needs no font library.

For each size: "NXF1", height, count, then per letter: code, advance x64,
left, width (u16 each), then its pixels (8 bits, height x width)."""
import struct
import sys
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont

here = Path(__file__).resolve().parent
fonts = here.parent / "noxen-shell" / "fonts"
package = here.parent / "devices/samsung-gtaxllte/pmaports/device-samsung-gtaxllte"
out = b""
for name, size, letters in (
    ("Inter-Regular.ttf", 168, "0123456789"),
    ("Inter-Regular.ttf", 84, "%"),
    ("Inter-Medium.ttf", 38, "".join(map(chr, range(32, 127)))),
    ("Inter-Regular.ttf", 29, "".join(map(chr, range(32, 127)))),
):
    f = ImageFont.truetype(str(fonts / name), size)
    up, down = f.getmetrics()
    h = up + down
    out += b"NXF1" + struct.pack("<HHHH", h, len(letters), up, 0)
    for ch in letters:
        l, t, r, b = f.getbbox(ch)
        w = max(0, r - l)
        im = Image.new("L", (max(w, 1), h))
        ImageDraw.Draw(im).text((-l, 0), ch, font=f, fill=255)
        out += struct.pack("<HHhH", ord(ch), round(f.getlength(ch) * 64), l, w) + (im.tobytes() if w else b"")
(package / "offcharge-letters.bin").write_bytes(out)
print(len(out), "bytes")

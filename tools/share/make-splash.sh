#!/bin/bash
# The start and charging pictures as a ZIP that a recovery installs.
#   tools/share/make-splash.sh PARAM-NOW.img PARAM-NEW.img "NAME" OUT.zip
# Both are whole images of PARAM; the ZIP holds the bytes of logo.jpg and
# lpm.jpg of the new one. It has Samsung's mark in it: not to share.
set -eu
H=$(cd "$(dirname "$0")" && pwd)
python3 -I - "$1" "$2" "$3" "$4" "$H/update-splash" <<'P'
import hashlib, io, sys, tarfile, zipfile
a, b = (open(p, "rb").read() for p in sys.argv[1:3]); name, out, ub = sys.argv[3:]
assert len(a) == len(b) == 8 << 20, "not PARAM"
h = lambda x: hashlib.sha256(x).hexdigest()
A, B = ([(m.name, m.size, m.offset_data) for m in tarfile.open(fileobj=io.BytesIO(x))] for x in (a, b))
assert A == B, "the lists of pictures differ"
rest, files, lines = [bytearray(a), bytearray(b)], {}, []
for n, size, at in A:
    if n not in ("logo.jpg", "lpm.jpg"):
        continue
    end = at + (size + 511) // 512 * 512
    assert at % 512 == 0 and b[at:at + 3] == b"\xff\xd8\xff"
    files[n] = b[at:end]
    lines.append(f"{n} {at // 512} {(end - at) // 512} {h(b[at:end])} {h(a[at - 512:at])} {h(a[at:end])} {h(b[at:end])}")
    for r in rest:
        r[at:end] = bytes(end - at)
assert len(files) == 2 and rest[0] == rest[1], "more than the two pictures differs"
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    d = "META-INF/com/google/android/"
    z.writestr(d + "update-binary", open(ub, "rb").read().replace(b"\r", b"")); z.writestr(d + "updater-script", "# see update-binary\n")
    z.writestr("name", name + "\n"); z.writestr("list", "\n".join(lines) + "\n")
    for n, x in files.items():
        z.writestr(n, x)
print("made:", out)
P

#!/usr/bin/env python3
"""What the packages here install and an image does not have yet, or has otherwise.

    refresh.py REPO IMAGE OUTDIR

Reads the install lines of the packages' APKBUILDs, compares each file with the
one in IMAGE (the whole disk image, no root needed) and leaves in OUTDIR the
files to bring in, with "list" for clean-image.sh. Files that are built
elsewhere (the shell, compiled programs) are named as "not here".
"""
import glob
import os
import re
import struct
import subprocess
import sys
import tempfile

repo, image, out = sys.argv[1:4]
PACKAGES = [("packaging/noxen-shell", ""), ("devices/samsung-gtaxllte/pmaports/device-samsung-gtaxllte", "devices/samsung-gtaxllte/pmaports/device-samsung-gtaxllte/")]
# the tablet's own state: made once, then the system's to change
STATE = ("/var/lib/noxen/",)
with open(image, "rb") as f:
    f.seek(1024 + 128 + 32)
    fs = "%s?offset=%d" % (image, struct.unpack("<Q", f.read(8))[0] * 512)

want, built = {}, []
for d, pre in PACKAGES:
    text = open(os.path.join(repo, d, "APKBUILD"), encoding="utf-8").read().replace("\\\n", " ")
    for m, src, dst in re.findall(r'install\s+-Dm(\d+)\s+(\S+)\s+"\$pkgdir"(\S+)', text):
        src = src.strip('"').replace('"$srcdir"/', "").replace('$srcdir"/', "").replace("$srcdir/", "")
        if src == "$f":
            continue
        (want.__setitem__(dst, (m, pre + src)) if os.path.isfile(os.path.join(repo, pre + src)) else built.append(dst))
    for pat, dst in re.findall(r'for f in (\S+); do.*?"\$pkgdir"(\S+?)"\$\(basename', text, re.S):
        for f in glob.glob(os.path.join(repo, pat)):
            want[dst + os.path.basename(f)] = ("644", os.path.relpath(f, repo).replace("\\", "/"))

os.makedirs(out, exist_ok=True)
with tempfile.TemporaryDirectory() as t:
    paths = sorted(want)
    cmds = "".join('dump "%s" %s/%d\n' % (p, t, i) for i, p in enumerate(paths))
    subprocess.run(["debugfs", "-f", "/dev/stdin", fs], input=cmds.encode(), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    lines = []
    for i, p in enumerate(paths):
        mode, src = want[p]
        new = open(os.path.join(repo, src), "rb").read()
        if b"\0" not in new[:4096]:
            new = new.replace(b"\r\n", b"\n")
        f = "%s/%d" % (t, i)
        old = open(f, "rb").read() if os.path.exists(f) else None
        if old == new or p.startswith(STATE):
            continue
        n = "%03d-%s" % (i, os.path.basename(p))
        open(os.path.join(out, n), "wb").write(new)
        lines.append("%s %s %s" % (mode, n, p))
        print("new    " if old is None else "changed", p)
# what older versions installed and this one does not
for p in ["/usr/libexec/noxen/" + f for f in ("noxen-charge", "noxen-cmdline", "noxen-bootfix", "noxen-gpu", "dtb-lumia.py", "noxen-preinstall", "noxen-firmware", "noxen-gpuflip")] + [
        "/usr/libexec/noxen-voice", "/etc/runlevels/default/noxen-firmware", "/etc/init.d/noxen-firmware", "/etc/modprobe.d/noxen-gpu.conf"]:
    lines.append("del - " + p)
# what the packages turn on when they are installed
lines.append("link /etc/init.d/noxen-bootguard /etc/runlevels/default/noxen-bootguard")
open(os.path.join(out, "list"), "w").write("".join(l + "\n" for l in lines))
for p in built:
    print("not here", p)

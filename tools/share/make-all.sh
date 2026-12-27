#!/bin/bash
# One ZIP with everything that is given: the system with its kernel, and the
# recovery and the start pictures when there are any.
#   tools/share/make-all.sh FULL.zip RECOVERY.zip SPLASH.zip OUT.zip
# From the ZIPs of make-share.sh, make-recovery-zip.sh and make-splash.sh ("-"
# for one that is not there). The last two hold Samsung's kernel and mark: such
# a ZIP is for the owner's tablet, not to share.
#   NOXEN_LOCK=ID and NOXEN_OPEN=nxopen   lock it for the tablet of that number
#   NOXEN_FOR=NAME and NOXEN_COPY=N      the tester it is for (testers.sh)
#   NOXEN_KEY=noxen-os.rsa                seal it (seal.py)
set -eu
H=$(cd "$(dirname "$0")" && pwd)
python3 -I - "$1" "$2" "$3" "$4" "$H/update-binary" "$H/art.txt" <<'P'
import hashlib, os, shutil, subprocess, sys, zipfile
full, rec, spl = (None if p == "-" else zipfile.ZipFile(p) for p in sys.argv[1:4]); out, ub, art = sys.argv[4:]
U = "META-INF/com/google/android/update-binary"
facts = full.read("facts").decode().rstrip("\n") + "\n"
if rec:
    f = dict(l.split("=", 1) for l in rec.read("facts").decode().split("\n") if l)
    facts += f"recovery_size={f['size']}\nrecovery_sha={f['sha']}\n"
if spl:
    facts += "pictures=2\n"
lock = os.environ.get("NOXEN_LOCK", "")
if lock:
    facts += "locked=1\n"
# one of several copies of a build: which one (testers.sh)
if os.environ.get("NOXEN_COPY"):
    facts += f"copy={int(os.environ['NOXEN_COPY'])}\n"
if os.environ.get("NOXEN_FOR"):
    facts += "for=" + "".join(c for c in os.environ["NOXEN_FOR"] if c.isalnum() or c in " ._-")[:40] + "\n"

def info(name, how, date=(2026, 1, 1, 0, 0, 0)):
    n = zipfile.ZipInfo(name, date); n.compress_type = how; n.external_attr = 0o755 << 16
    return n

with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, allowZip64=False) as z:
    def put(name, src):
        """A part as it is, or locked: its own salt, so no two are alike"""
        if not lock:
            with z.open(info(name, zipfile.ZIP_STORED if name.endswith(".gz") else zipfile.ZIP_DEFLATED), "w", force_zip64=False) as b:
                shutil.copyfileobj(src, b, 1 << 20)
            return
        salt = os.urandom(16)
        k = hashlib.pbkdf2_hmac("sha256", lock.encode(), salt, 60000, 48)
        p = subprocess.Popen(["openssl", "enc", "-aes-256-ctr", "-K", k[:32].hex(), "-iv", k[32:].hex()], stdin=subprocess.PIPE, stdout=subprocess.PIPE)
        import threading
        def feed():
            shutil.copyfileobj(src, p.stdin, 1 << 20); p.stdin.close()
        t = threading.Thread(target=feed); t.start()
        with z.open(info(name + ".nx", zipfile.ZIP_STORED), "w") as b:
            b.write(b"NXE1" + salt); shutil.copyfileobj(p.stdout, b, 1 << 20)
        t.join()
        assert p.wait() == 0, "openssl"

    import io
    z.writestr(info(U, zipfile.ZIP_DEFLATED), open(ub, "rb").read().replace(b"\r", b""))
    z.writestr(info("facts", zipfile.ZIP_DEFLATED), facts)
    if lock:
        z.writestr(info("nxopen", zipfile.ZIP_DEFLATED), open(os.environ["NOXEN_OPEN"], "rb").read())
        put("hello", io.BytesIO(b"NOXEN"))
    for i in full.infolist():
        if i.filename in (U, "facts", "art"): continue
        if i.filename in ("boot.img", "system.img.gz"):
            with full.open(i) as a: put(i.filename, a)
        else:
            z.writestr(info(i.filename, zipfile.ZIP_DEFLATED), full.read(i))
    z.writestr(info("art", zipfile.ZIP_DEFLATED), open(art, "rb").read().replace(b"\r", b""))
    if rec:
        with rec.open("recovery.img") as a: put("recovery.img", a)
    if spl:
        for n in ("list", "logo.jpg", "lpm.jpg"):
            with spl.open(n) as a: put(n, a)
assert zipfile.ZipFile(out).testzip() is None
P
[ -z "${NOXEN_KEY:-}" ] || python3 -I "$H/seal.py" "$NOXEN_KEY" "$4"
echo "made: $4, $(($(stat -c %s "$4") / 1048576)) MB"

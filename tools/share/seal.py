#!/usr/bin/env python3
"""Seals a ZIP: whoever changes one byte of it breaks the seal.

    seal.py KEY.rsa FILE.zip          puts the seal on (needs openssl)
    seal.py --check KEY.rsa.pub FILE  says whether it is whole

The seal is the ZIP's comment: "NOXENSIG" and the RSA signature (SHA-256) of all
bytes before the comment. ZIP programs open the file as before, and NOXEN
Recovery refuses a sealed file that was changed. The key never goes with it.
"""
import os
import struct
import subprocess
import sys
import tempfile

MARK = b"NOXENSIG"


def feed(cmd, f, n):
    p = subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE)
    f.seek(0)
    while n:
        b = f.read(min(n, 1 << 20))
        assert b, "the file ended early"
        p.stdin.write(b)
        n -= len(b)
    p.stdin.close()
    out = p.stdout.read()
    return p.wait(), out


def main():
    check = sys.argv[1] == "--check"
    key, path = sys.argv[2:4] if check else sys.argv[1:3]
    size = os.path.getsize(path)
    with open(path, "rb" if check else "r+b") as f:
        f.seek(max(0, size - 2048))
        tail = f.read()
        at = tail.rfind(MARK)
        if check:
            assert at >= 2, "there is no seal"
            sig = tail[at + 8:]
            assert struct.unpack("<H", tail[at - 2:at])[0] == len(sig) + 8, "the seal is cut"
            with tempfile.TemporaryDirectory() as d:
                s = os.path.join(d, "s")
                open(s, "wb").write(sig)
                ok = feed(["openssl", "dgst", "-sha256", "-verify", key, "-signature", s], f, size - len(sig) - 10)[0] == 0
            print("whole" if ok else "CHANGED")
            sys.exit(not ok)
        assert at < 0, "it is sealed already"
        assert tail[-22:-18] == b"PK\5\6" and tail[-2:] == b"\0\0", "not a ZIP without a comment"
        r, sig = feed(["openssl", "dgst", "-sha256", "-sign", key], f, size - 2)
        assert r == 0 and len(sig) in (256, 384, 512), "openssl could not sign it"
        f.seek(size - 2)
        f.write(struct.pack("<H", len(sig) + 8) + MARK + sig)
    print("sealed")


if __name__ == "__main__":
    main()

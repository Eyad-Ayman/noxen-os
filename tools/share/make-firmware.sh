#!/bin/bash
# The firmware as a ZIP that a recovery installs, or a kernel's way back.
#   tools/share/make-firmware.sh BOOT.img VERSION TOOLS NAME OUT.zip [MODULES.tar.xz]
# VERSION: the kernel's (uname -r). Without MODULES it is a way back: the
# drivers must be on the tablet already. TOOLS: as for make-update.sh
set -eu
HERE=$(cd "$(dirname "$0")" && pwd); B=$1 V=$2 X=$3 N=$4 OUT=$5 M=${6:-}
[ "$(head -c 8 "$B")" = 'ANDROID!' ] && [ "$(stat -c %s "$B")" -le 33554432 ] || { echo "NOT MADE: not a boot image for BOOT" >&2; exit 1; }
grep -ac "$V" >/dev/null <(python3 -I - "$B" <<'P'
import gzip, struct, sys, zlib
b = open(sys.argv[1], "rb").read(); k, p = struct.unpack("<I", b[8:12])[0], struct.unpack("<I", b[36:40])[0]
d = b[p:p + k]
if d[:2] == b"\x1f\x8b": d = zlib.decompressobj(31).decompress(d)
sys.stdout.buffer.write(d)
P
) || { echo "NOT MADE: the kernel in it is not $V" >&2; exit 1; }
T=$(mktemp -d /tmp/noxen-firmware.XXXXXX); trap 'rm -rf "${T:?}"' EXIT
mkdir -p "$T/z/META-INF/com/google/android" "$T/z/tools"
tr -d '\r' < "$HERE/update-firmware" > "$T/z/META-INF/com/google/android/update-binary"; echo "# the update-binary does it all" > "$T/z/META-INF/com/google/android/updater-script"
cp "$B" "$T/z/boot.img"; cp "$X"/* "$T/z/tools/"; kind=back
if [ -n "$M" ]; then
	kind=new; mkdir "$T/m"; tar -xf "$M" -C "$T/m"; [ -s "$T/m/usr/lib/modules/$V/modules.dep" ] || { echo "NOT MADE: no drivers for $V" >&2; exit 1; }
	find "$T/m/usr/lib/modules/$V" -type l -delete
	mv "$T/m/usr/lib/modules/$V" "$T/z/modules"; (cd "$T/z/modules" && find . -type f | sort | xargs -d '\n' sha256sum) > "$T/z/sums"
fi
printf 'name=%s\nkind=%s\nmodules=%s\nboot_size=%s\nboot_sha=%s\n' "$N" "$kind" "$V" "$(stat -c %s "$B")" "$(sha256sum < "$B" | cut -c1-64)" > "$T/z/facts"
for f in LICENSE NOTICE; do cp "$HERE/../../$f" "$T/z/" 2>/dev/null || true; done
python3 -I - "$T/z" "$OUT.new" <<'P'
import os, sys, zipfile
with zipfile.ZipFile(sys.argv[2], "w", zipfile.ZIP_DEFLATED) as z:
    for d, ds, fs in os.walk(sys.argv[1]):
        ds.sort()
        for f in sorted(fs):
            p = os.path.join(d, f); i = zipfile.ZipInfo(os.path.relpath(p, sys.argv[1]), (2026, 1, 1, 0, 0, 0))
            i.external_attr = 0o755 << 16; i.compress_type = zipfile.ZIP_DEFLATED; z.writestr(i, open(p, "rb").read())
P
mv "$OUT.new" "$OUT"; unzip -tq "$OUT" >/dev/null; echo "made: $OUT, $(($(stat -c %s "$OUT") / 1048576)) MB"

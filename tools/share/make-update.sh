#!/bin/bash
# Makes a ZIP that renews some files of an installed NOXEN OS from a recovery.
#   tools/share/make-update.sh FILES LIST TOOLS NAME OUT.zip
# LIST: a line "MODE NAME PATH" for each file in FILES. TOOLS: debugfs, e2fsck
# and their libraries for aarch64 (see system/recovery/build.py)
set -eu
HERE=$(cd "$(dirname "$0")" && pwd); F=$1 L=$2 X=$3 V=$4 OUT=$5
T=$(mktemp -d /tmp/noxen-update.XXXXXX); trap 'rm -rf "${T:?}"' EXIT
mkdir -p "$T/z/META-INF/com/google/android" "$T/z/files" "$T/z/tools"
tr -d '\r' < "$HERE/update-files" > "$T/z/META-INF/com/google/android/update-binary"; echo "# the update-binary does it all" > "$T/z/META-INF/com/google/android/updater-script"
while read -r m n p; do cp "$F/$n" "$T/z/files/$n"; echo "$m $(sha256sum "$F/$n" | cut -c1-64) $n $p"; done < "$L" > "$T/z/list"
cp "$X"/* "$T/z/tools/"; echo "$V" > "$T/z/version"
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
mv "$OUT.new" "$OUT"; (cd "$(dirname "$OUT")" && sha256sum "$(basename "$OUT")" > "$(basename "$OUT").sha256"); echo "made: $OUT, $(($(stat -c %s "$OUT") / 1048576)) MB"

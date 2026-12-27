#!/bin/bash
# A recovery image as a ZIP that a recovery installs.
#   tools/share/make-recovery-zip.sh RECOVERY.img "NAME" OUT.zip
# The image holds Samsung's kernel: the ZIP is for the owner's tablet, not to share.
set -eu
I=$1 N=$2 OUT=$(realpath -m "$3"); H=$(cd "$(dirname "$0")" && pwd)
no() { echo "NOT MADE: $*" >&2; exit 1; }
[ "$(head -c 8 "$I")" = 'ANDROID!' ] || no "not a recovery image"
[ "$(stat -c %s "$I")" -le 39845888 ] || no "larger than RECOVERY (38 MB)"
W=$(mktemp -d); trap 'rm -rf "${W:?}"' EXIT; D=$W/META-INF/com/google/android; mkdir -p "$D"
tr -d '\r' < "$H/update-recovery" > "$D/update-binary"; chmod 755 "$D/update-binary"; echo "# see update-binary" > "$D/updater-script"
cp "$I" "$W/recovery.img"
printf 'name=%s\nsize=%s\nsha=%s\n' "$N" "$(stat -c %s "$I")" "$(sha256sum < "$I" | cut -c1-64)" > "$W/facts"
rm -f "$OUT"; python3 -I - "$W" "$OUT" <<'P'
import os, sys, zipfile
w, out = sys.argv[1:]
names = ["META-INF/com/google/android/update-binary", "META-INF/com/google/android/updater-script", "facts", "recovery.img"]
with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
    for n in names:
        z.write(os.path.join(w, n), n)
P
unzip -tq "$OUT" >/dev/null || no "the ZIP is damaged"
echo "made: $OUT, $(du -m "$OUT" | cut -f1) MB"

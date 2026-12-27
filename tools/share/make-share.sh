#!/bin/bash
# Makes the ZIP that installs NOXEN OS from a recovery.
#   tools/share/make-share.sh FOLDER OUT.zip
# FOLDER holds a clean build's boot.img and samsung-gtaxllte.img (or .img.zst),
# as devices/samsung-gtaxllte/build.sh makes them. Never a copy of a tablet
# that was used: this looks for signs of a person in it, and stops at the first.
set -eu
HERE=$(cd "$(dirname "$0")" && pwd)
IN=${1:?FOLDER} OUT=${2:?OUT.zip}
V=${NOXEN_VERSION:-$(tr -d ' \r\n' < "$HERE/../../RELEASE")}
T=$(mktemp -d /tmp/noxen-share.XXXXXX)
trap 'rm -rf "${T:?}"' EXIT
no() { echo "NOT MADE: $*" >&2; exit 1; }

img=$IN/samsung-gtaxllte.img
if [ -s "$img.zst" ]; then zstd -dqf --sparse "$img.zst" -o "$T/system.img"; img=$T/system.img; fi
[ -s "$img" ] || no "no samsung-gtaxllte.img in $IN"
[ "$(head -c 8 "$IN/boot.img")" = "ANDROID!" ] || no "boot.img is not a start image"
[ "$(stat -c %s "$IN/boot.img")" -le 33554432 ] || no "boot.img is larger than BOOT"

# ---------- whose is it?
begin() { od -An -tu8 -j $((1024 + ($1 - 1) * 128 + 32)) -N8 "$img" | tr -d ' '; }
[ "$(dd if="$img" bs=1 skip=512 count=8 status=none)" = "EFI PART" ] || no "the image has no partitions"
fs="$img?offset=$(($(begin 2) * 512))"
dbg() { debugfs -R "$1" "$fs" 2>/dev/null; }
# files in a folder of the image, by name (not . and ..)
names() { dbg "ls -p $1" | cut -d/ -f6 | grep -vxE '\.|\.\.|' || true; }
there() { dbg "stat $1" | grep -q "Inode:"; }
there /usr/bin/noxen-shell || no "there is no NOXEN OS in the image"
last=$(dbg "show_super_stats -h" | sed -n 's/^Last mounted on: *//p')
case "$last" in / | /sysroot | /sysroot/) no "a tablet already ran this system (last mounted on $last). Take a clean build" ;; esac
found=
sign() { found="$found
  $1"; }
for p in /etc/NetworkManager/system-connections /var/lib/NetworkManager /var/lib/bluetooth /root/.ssh /home/user/.ssh /home/user/.config/noxen /home/user/.local/share/noxen \
	/home/user/Documents /home/user/Pictures /home/user/Downloads /home/user/DCIM /var/lib/waydroid; do
	n=$(names "$p" | head -n 3 | tr '\n' ' '); [ -z "$n" ] || sign "$p: $n"
done
for p in /etc/ssh/ssh_host_rsa_key /etc/ssh/ssh_host_ed25519_key /etc/ssh/ssh_host_ecdsa_key /home/user/.ash_history /home/user/.bash_history /root/.ash_history; do there "$p" && sign "$p"; done
for n in $(names /etc/apk/keys); do case "$n" in *.pub) ;; *) sign "a private key: /etc/apk/keys/$n" ;; esac; done
for p in /usr/share/noxen /usr/share/plymouth/themes/noxen /usr/share/noxen/charge; do for n in $(names "$p"); do case "$n" in device-mark*) sign "Samsung's mark: $p/$n" ;; esac; done; done
if [ "${NOXEN_PRIVATE:-0}" = 1 ]; then
	# the owner's own tablet (see clean-image.sh): its mark and the owner's
	# public key may stay, nothing else. The ZIP must never be given away
	found=$(printf '%s\n' "$found" | grep -v -e "Samsung's mark:" -e "/home/user/.ssh:" -e '^$' || true)
fi
[ -z "$found" ] || no "this is not a clean image:$found"

# ---------- the ZIP
mkdir -p "$T/z/META-INF/com/google/android"
tr -d '\r' < "$HERE/update-binary" > "$T/z/META-INF/com/google/android/update-binary"
echo "# the update-binary does it all" > "$T/z/META-INF/com/google/android/updater-script"
cp "$IN/boot.img" "$T/z/boot.img"
if command -v pigz >/dev/null; then pigz -9 -nc "$img" > "$T/z/system.img.gz"; else gzip -9 -nc "$img" > "$T/z/system.img.gz"; fi
sha() { sha256sum "$1" | cut -c1-64; }
{
	echo "version=$V"
	# which build it is, as the system itself says (number.sh)
	dbg "cat /usr/share/noxen/build" | grep -E '^(number|kind|date|serial)=[A-Za-z0-9.-]+$' | sed 's/^/build_/' || true
	echo "system_size=$(stat -c %s "$img")"; echo "system_sha=$(sha "$img")"
	echo "boot_size=$(stat -c %s "$IN/boot.img")"; echo "boot_sha=$(sha "$IN/boot.img")"
} > "$T/z/facts"
for f in LICENSE NOTICE; do [ -s "$HERE/../../$f" ] && cp "$HERE/../../$f" "$T/z/"; done
python3 -I - "$T/z" "$T/out.zip" <<'P'
import os, sys, zipfile
# always the same file from the same build: one date, one order
with zipfile.ZipFile(sys.argv[2], "w") as z:
    for d, ds, fs in os.walk(sys.argv[1]):
        ds.sort()
        for f in sorted(fs):
            p = os.path.join(d, f)
            i = zipfile.ZipInfo(os.path.relpath(p, sys.argv[1]), (2026, 1, 1, 0, 0, 0))
            i.external_attr = 0o755 << 16
            i.compress_type = zipfile.ZIP_STORED if f.endswith(".gz") else zipfile.ZIP_DEFLATED
            i.file_size = os.path.getsize(p)
            with open(p, "rb") as r, z.open(i, "w") as w:
                while b := r.read(1 << 20):
                    w.write(b)
P
[ "$(stat -c %s "$T/out.zip")" -lt 4294967295 ] || no "over 4 GB: a memory card's FAT32 can't hold it"
cp "$T/out.zip" "$OUT.new" && mv "$OUT.new" "$OUT"
(cd "$(dirname "$OUT")" && sha256sum "$(basename "$OUT")" > "$(basename "$OUT").sha256")
echo "made: $OUT, $(($(stat -c %s "$OUT") / 1048576)) MB"

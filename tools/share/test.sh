#!/bin/bash
# The share ZIP on made-up partitions: test.sh (Linux, no root)
set -u
HERE=$(cd "$(dirname "$0")" && pwd)
T=$(mktemp -d /tmp/noxen-share-test.XXXXXX); trap 'rm -rf "${T:?}"' EXIT
F=0; ok() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; F=$((F + 1)); fi; }
mk() { # DIR of the root -> image
	mkdir -p "$T/in" "$T/b"; { printf 'ANDROID!'; head -c 300000 /dev/urandom; } > "$T/in/boot.img"
	rm -f "$T/in/samsung-gtaxllte.img"; truncate -s 40M "$T/in/samsung-gtaxllte.img"
	sgdisk -n1:2048:+4M -n2:0:0 "$T/in/samsung-gtaxllte.img" >/dev/null
	b=$(sgdisk -i2 "$T/in/samsung-gtaxllte.img" | sed -n 's/^First sector: \([0-9]*\).*/\1/p')
	mke2fs -q -t ext4 ${2:-} -d "$1" -E offset=$((b * 512)) "$T/in/samsung-gtaxllte.img" 30M 2>/dev/null
}
make() { bash "$HERE/make-share.sh" "$T/in" "$T/s.zip" > "$T/out" 2>&1; R=$?; }
root() { rm -rf "${T:?}/r"; mkdir -p "$T/r/usr/bin" "$T/r/etc/apk/keys" "$T/r/etc/NetworkManager/system-connections" "$T/r/home/user"; echo x > "$T/r/usr/bin/noxen-shell"; echo k > "$T/r/etc/apk/keys/noxen.rsa.pub"; }
root; mk "$T/r"; make; ok "a clean image is packed" '[ $R = 0 ] && [ -s $T/s.zip ] && [ -s $T/s.zip.sha256 ]'; [ $R = 0 ] || cat "$T/out"
h=$(sha256sum < "$T/s.zip"); make; ok "the same build gives the same file" '[ "$h" = "$(sha256sum < $T/s.zip)" ]'
cp "$T/in/samsung-gtaxllte.img" "$T/want"; cp "$T/in/boot.img" "$T/wantb"; cp "$T/s.zip" "$T/good.zip"
no() { mk "$T/r" "${2:-}"; rm -f "$T/s.zip"; make; ok "refuses $1" '[ $R != 0 ] && [ ! -e $T/s.zip ] && grep -q "NOT MADE" $T/out'; }
root; echo psk > "$T/r/etc/NetworkManager/system-connections/home.nmconnection"; no "a Wi-Fi password"
root; mkdir "$T/r/home/user/.ssh"; echo k > "$T/r/home/user/.ssh/authorized_keys"; no "a person's keys"
root; echo k > "$T/r/etc/apk/keys/noxen.rsa"; no "a private key"
root; mkdir "$T/r/etc/ssh"; echo k > "$T/r/etc/ssh/ssh_host_rsa_key"; no "a tablet's own key"
root; mkdir -p "$T/r/home/user/.config/noxen"; echo '{}' > "$T/r/home/user/.config/noxen/data.json"; no "a person's settings"
root; mkdir -p "$T/r/usr/share/noxen"; echo x > "$T/r/usr/share/noxen/device-mark.png"; no "Samsung's mark"
root; no "a system that ran" "-M /"
root; rm "$T/r/usr/bin/noxen-shell"; no "something that is not NOXEN OS"

fresh() { rm -rf "${T:?}/by" "${T:?}/keep"; mkdir -p "$T/by"; head -c 60M /dev/urandom > "$T/by/SYSTEM"; head -c 2M /dev/urandom > "$T/by/BOOT"; cp "$T/by/BOOT" "$T/oldb"; a=$(cat "$T/by/SYSTEM" "$T/by/BOOT" | sha256sum); }
unzip -p "$T/good.zip" META-INF/com/google/android/update-binary > "$T/ub"
inst() { env NX_BY="$T/by" NX_KEEP="$T/keep" NX_DEVICE="${D:-gtaxllte}" NX_BATTERY="${B:-80}" sh "$T/ub" 3 1 "${1:-$T/good.zip}" > "$T/out" 2>&1; R=$?; }
same='[ $R != 0 ] && [ "$a" = "$(cat $T/by/SYSTEM $T/by/BOOT | sha256sum)" ]'
fresh; D=gtaxlwifi inst; ok "another tablet: nothing is written" "$same"
B=12 inst; ok "low battery: nothing is written" "$same"
python3 -I - "$T/good.zip" "$T/bad.zip" <<'P'
import sys, zipfile
a = zipfile.ZipFile(sys.argv[1]); b = zipfile.ZipFile(sys.argv[2], "w")
for n in a.namelist():
    d = a.read(n)
    b.writestr(n, d if n != "boot.img" else d[:-9] + b"123456789")
b.close()
P
inst "$T/bad.zip"; ok "a damaged file: nothing is written" "$same"
truncate -s 20M "$T/by/SYSTEM"; a=$(cat "$T/by/SYSTEM" "$T/by/BOOT" | sha256sum); inst; ok "too small: nothing is written" "$same"
fresh; inst; ok "installs" '[ $R = 0 ] && cmp -s -n $(stat -c %s $T/want) $T/want $T/by/SYSTEM && cmp -s -n $(stat -c %s $T/wantb) $T/wantb $T/by/BOOT'; [ $R = 0 ] || cat "$T/out"
ok "keeps the BOOT from before" 'cmp -s $T/oldb $T/keep/boot-before-install.img'
ok "writes no further than it should" '[ $(stat -c %s $T/by/SYSTEM) = 62914560 ]'
# locked for one tablet, and sealed
if c=$(ls /usr/lib/*/libcrypto.so.3 2>/dev/null | head -n 1) && gcc -O2 -o "$T/nxopen" "$HERE/open/nxopen.c" "$c" 2>/dev/null; then
	openssl genrsa -out "$T/key" 4096 2>/dev/null; openssl rsa -in "$T/key" -pubout -out "$T/key.pub" 2>/dev/null
	NOXEN_LOCK=5200abc NOXEN_OPEN="$T/nxopen" NOXEN_KEY="$T/key" bash "$HERE/make-all.sh" "$T/good.zip" - - "$T/l.zip" >/dev/null
	unzip -p "$T/l.zip" META-INF/com/google/android/update-binary > "$T/ub"
	export NX_OPEN="$T/nxopen"
	fresh; NX_TABLET=5200abd inst "$T/l.zip"; ok "locked: another tablet cannot open it" "$same"
	fresh; NX_TABLET="x 5200abc" inst "$T/l.zip"; ok "locked: its own tablet installs it" '[ $R = 0 ] && cmp -s -n $(stat -c %s $T/want) $T/want $T/by/SYSTEM && cmp -s -n $(stat -c %s $T/wantb) $T/wantb $T/by/BOOT'; [ $R = 0 ] || cat "$T/out"
	ok "locked: the start image is not readable in it" '! grep -aq "ANDROID!" $T/l.zip'
	ok "the seal is whole" 'python3 -I $HERE/seal.py --check $T/key.pub $T/l.zip | grep -qx whole'
	python3 -I -c 'import sys,zipfile
p = sys.argv[1]; at = zipfile.ZipFile(p).getinfo("boot.img.nx").header_offset + 5000
f = open(p, "r+b"); f.seek(at); c = f.read(1); f.seek(at); f.write(bytes([c[0] ^ 1]))' "$T/l.zip"
	ok "one changed byte breaks the seal" '! python3 -I $HERE/seal.py --check $T/key.pub $T/l.zip >/dev/null 2>&1'
	fresh; NX_TABLET=5200abc inst "$T/l.zip"; ok "and nothing of it is written" "$same"
else echo "skip  the lock: no gcc or libcrypto"; fi
echo "failed: $F"; exit $F

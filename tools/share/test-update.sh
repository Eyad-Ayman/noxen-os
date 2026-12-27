#!/bin/bash
# The update ZIP on a made-up SYSTEM: test-update.sh (Linux, no root)
set -u
HERE=$(cd "$(dirname "$0")" && pwd); T=$(mktemp -d /tmp/noxen-upt.XXXXXX); trap 'rm -rf "${T:?}"' EXIT
F=0; ok() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; F=$((F + 1)); fi; }
mkdir -p "$T/r/usr/bin" "$T/r/usr/libexec/noxen" "$T/n" "$T/x" "$T/by" "$T/keep" "$T/tmp"
head -c 9M /dev/urandom > "$T/r/usr/bin/noxen-shell"; echo old > "$T/r/usr/libexec/noxen/helper"; echo mine > "$T/r/usr/bin/other"; chmod 755 "$T/r/usr/bin/"*
head -c 12M /dev/urandom > "$T/n/shell"; echo new > "$T/n/helper"; echo x > "$T/x/none"
printf '755 shell /usr/bin/noxen-shell\n755 helper /usr/libexec/noxen/helper\n' > "$T/l"
bash "$HERE/make-update.sh" "$T/n" "$T/l" "$T/x" "test" "$T/u.zip" >/dev/null
unzip -p "$T/u.zip" META-INF/com/google/android/update-binary > "$T/ub"
fresh() { rm -rf "$T/keep/before-update"; truncate -s 0 "$T/by/SYSTEM"; truncate -s 92M "$T/by/SYSTEM"; sgdisk -n1:2048:+4M -n2:0:0 "$T/by/SYSTEM" >/dev/null
	o=$(($(sgdisk -i2 "$T/by/SYSTEM" | sed -n 's/^First sector: \([0-9]*\).*/\1/p') * 512)); mke2fs -q -t ext4 -O metadata_csum_seed,orphan_file -d "$T/r" -E offset=$o "$T/by/SYSTEM" ${1:-80M} 2>/dev/null; a=$(sha256sum < "$T/by/SYSTEM"); }
inst() { env NX_BY="$T/by" NX_KEEP="$T/keep" NX_TMP="$T/tmp" NX_TOOLS=1 NX_DEVICE="${D:-gtaxllte}" NX_BATTERY="${B:-80}" ${S:-sh} "$T/ub" 3 1 "${1:-$T/u.zip}" > "$T/out" 2>&1; R=$?; }
has() { debugfs -R "dump $1 $T/o" "$T/by/SYSTEM?offset=$o" 2>/dev/null; cmp -s "$T/o" "$2"; }
same='[ $R != 0 ] && [ "$a" = "$(sha256sum < $T/by/SYSTEM)" ]'
fresh; D=gtaxlwifi inst; ok "another tablet: nothing is written" "$same"; B=12 inst; ok "low battery: nothing is written" "$same"
python3 -I -c 'import sys,zipfile
a=zipfile.ZipFile(sys.argv[1]);b=zipfile.ZipFile(sys.argv[2],"w")
for n in a.namelist(): b.writestr(n, a.read(n) if n!="files/helper" else b"bad")' "$T/u.zip" "$T/bad.zip"
inst "$T/bad.zip"; ok "a damaged file: nothing is written" "$same"
inst; ok "installs" '[ $R = 0 ] && has /usr/bin/noxen-shell $T/n/shell && has /usr/libexec/noxen/helper $T/n/helper'; [ $R = 0 ] || cat "$T/out"
ok "the others stay" 'has /usr/bin/other $T/r/usr/bin/other'
ok "the file system is whole" 'e2fsck -fn "$T/by/SYSTEM?offset=$o" >/dev/null 2>&1'
ok "mode and owner" 'debugfs -R "stat /usr/bin/noxen-shell" "$T/by/SYSTEM?offset=$o" 2>/dev/null | tr "\n" " " | grep -q "Mode:  0755.*User:     0   Group:     0.*Links: 1"'
ok "nothing is left beside it" '! debugfs -R "ls -p /usr/bin" "$T/by/SYSTEM?offset=$o" 2>/dev/null | grep -q nxnew'
ok "the old ones are kept" 'cmp -s $T/r/usr/bin/noxen-shell $T/keep/before-update/shell'
inst; ok "a second time too" '[ $R = 0 ] && has /usr/bin/noxen-shell $T/n/shell'
stopped() { debugfs -w -R "feature needs_recovery" "$T/by/SYSTEM?offset=$o" >/dev/null 2>&1; a=$(sha256sum < "$T/by/SYSTEM"); }
fresh; stopped; inst
if [ "$(id -u)" = 0 ]; then ok "after a sudden stop" '[ $R = 0 ] && has /usr/bin/noxen-shell $T/n/shell'; else ok "after a sudden stop, no loop device: nothing is written" "$same"; fi
fresh 20M; inst; ok "no room: the old ones are there" '[ $R != 0 ] && has /usr/bin/noxen-shell $T/r/usr/bin/noxen-shell && has /usr/libexec/noxen/helper $T/r/usr/libexec/noxen/helper && e2fsck -fn "$T/by/SYSTEM?offset=$o" >/dev/null 2>&1'; tail -3 "$T/out"
echo "failed: $F"; exit $F

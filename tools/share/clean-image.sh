#!/bin/bash
# A copy of a tablet's own SYSTEM made ready for a first installation.
#   tools/share/clean-image.sh SYSTEM.img OUT.img LIST FILES
# SYSTEM.img is a copy of the whole partition. Networks, keys, logs and what
# the system wrote about its tablet go; the files of LIST (MODE NAME PATH, in
# FILES) come in, "del - PATH" goes, "link TARGET PATH" is a link; free space is left empty, so nothing deleted stays readable.
# What this makes still has the tablet's password: for its owner, not to share.
set -eu
IN=$1 OUT=$2 L=$3 F=$4
no() { echo "NOT MADE: $*" >&2; exit 1; }
W=$(mktemp -d "$(dirname "$OUT")/clean.XXXXXX"); trap 'rm -rf "${W:?}"' EXIT
at() { od -An -tu8 -j $((1024 + 128 + 32)) -N8 "$1" | tr -d ' '; }
o=$(($(at "$IN") * 512)); [ $((o % 1048576)) = 0 ] || no "the second partition does not begin at a whole MB"
# the system by itself: e2fsck cannot bring in the journal of one inside a larger file
b=$(od -An -tu8 -j $((1024 + 128 + 40)) -N8 "$IN" | tr -d ' '); size=$(((b + 1) * 512 - o)); fs=$W/fs.img
dd if="$IN" of="$fs" bs=1M skip=$((o / 1048576)) count=$size iflag=count_bytes,fullblock conv=sparse status=none
r=0; e2fsck -fy "$fs" > "$W/check" 2>&1 || r=$?; [ $r -lt 4 ] || { tail -20 "$W/check"; no "the copy does not hold together"; }
d() { debugfs -R "$1" "$fs" 2>/dev/null; }
names() { d "ls -p $1" | cut -d/ -f6 | grep -vxE '\.|\.\.|' || true; }
isdir() { d "stat $1" | grep -q "Type: directory"; }
C=$W/cmds; : > "$C"
gone() {
	echo "$1" > "$W/level"; : > "$W/dirs"
	while [ -s "$W/level" ]; do
		sed 's/.*/ls -p "&"/' "$W/level" > "$W/ls"; : > "$W/next"
		debugfs -f "$W/ls" "$fs" 2>/dev/null | awk -v C="$C" -v N="$W/next" '
			/^debugfs: ls -p "/ { d = $0; sub(/^debugfs: ls -p "/, "", d); sub(/"$/, "", d); next }
			/^\// { split($0, f, "/"); if (f[6] == "." || f[6] == ".." || f[6] == "") next
				if (f[3] ~ /^04/) print d "/" f[6] > N; else print "rm \"" d "/" f[6] "\"" >> C }'
		cat "$W/next" >> "$W/dirs"; mv "$W/next" "$W/level"
	done
	tac "$W/dirs" | sed 's/.*/rmdir "&"/' >> "$C"
}
for p in /etc/NetworkManager/system-connections /var/lib/NetworkManager /var/lib/bluetooth /root/.ssh /root/.local /var/cache/apk /var/tmp /tmp; do if isdir "$p"; then gone "$p"; fi; done
for n in $(names /var); do case $n in noxen-prev*) gone "/var/$n"; echo "rmdir /var/$n" >> "$C" ;; esac; done
for n in $(names /var/log); do isdir "/var/log/$n" || echo "rm /var/log/$n" >> "$C"; done
for n in $(names /etc/ssh); do case $n in ssh_host_*) echo "rm /etc/ssh/$n" >> "$C" ;; esac; done
for p in /root/.ash_history /root/.bash_history /var/lib/noxen/last-time /var/lib/noxen/saver /var/lib/noxen/perf /var/lib/noxen/oc-testing /var/lib/noxen/usb-mac /var/lib/dbus/machine-id /etc/machine-id; do echo "rm $p" >> "$C"; done
while read -r m n p; do
	case $m in
	del) echo "rm $p" >> "$C"; continue ;;
	link) printf 'rm %s\nsymlink %s %s\n' "$p" "$p" "$n" >> "$C"; continue ;;
	esac
	# its folders, when they are new
	q=; for x in $(dirname "$p" | tr / ' '); do q=$q/$x; isdir "$q" || grep -qxF "mkdir $q" "$C" || printf 'mkdir %s\nsif %s mode 040755\n' "$q" "$q" >> "$C"; done
	cat >> "$C" <<T
rm $p
write "$F/$n" $p
sif $p mode 0100$m
sif $p uid 0
sif $p gid 0
T
done < "$L"
# a new system says it was never mounted
echo "ssv last_mounted \"\"" >> "$C"
debugfs -w -f "$C" "$fs" > "$W/log" 2>&1
r=0; e2fsck -fy "$fs" > "$W/check2" 2>&1 || r=$?; [ $r -lt 4 ] || { tail -20 "$W/check2"; no "the cleaned copy does not hold together"; }
while read -r m n p; do
	case $m in
	del) ! d "stat $p" | grep -q "^Inode:" || no "$p is still in it" ;;
	link) d "stat $p" | grep -qF "\"$n\"" || no "$p is not in it" ;;
	*) rm -f "$W/back"; d "dump $p $W/back"; cmp -s "$W/back" "$F/$n" || no "$p is not in it" ;;
	esac
done < "$L"
# everything outside the files is empty in the new one; the partition tables and the first partition are the same
rm -f "$OUT.new"; truncate -s "$(stat -c %s "$IN")" "$OUT.new"
dd if="$IN" of="$OUT.new" bs=1M count=$((o / 1048576)) conv=notrunc,sparse status=none
e2image -ra -O "$o" "$fs" "$OUT.new" > "$W/im" 2>&1 || { tail -5 "$W/im"; no "e2image"; }
s=$(stat -c %s "$IN"); dd if="$IN" of="$OUT.new" bs=512 skip=$((s / 512 - 33)) seek=$((s / 512 - 33)) conv=notrunc status=none
e2fsck -fn "$OUT.new?offset=$o" > /dev/null 2>&1 || no "the new image does not hold together"
mv "$OUT.new" "$OUT"; echo "made: $OUT, $(du -m "$OUT" | cut -f1) MB used"

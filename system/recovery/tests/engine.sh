#!/bin/bash
# The recovery's tools on made-up partitions, in a folder of their own.
# engine.sh WORKDIR   (needs e2fsprogs 1.47 and sgdisk; pigz or gzip; no root)
set -u
HERE=$(cd "$(dirname "$0")/.." && pwd)
T=${1:?a folder to work in}/nx-engine-test
[ ! -e "$T" ] || { echo "$T is there already"; exit 2; }
mkdir -p "$T/by" "$T/bin" "$T/sd" "$T/root/usr/bin" "$T/root/etc" "$T/root/var/log" "$T/boot"
export PATH="$T/bin:/usr/sbin:/sbin:$PATH"
tr -d '\r' < "$HERE/overlay/sbin/nx" > "$T/nx"
# nothing here may touch the PC: these do nothing
for c in mount umount; do printf '#!/bin/sh\nexit 1\n' > "$T/bin/$c"; done
command -v pigz >/dev/null || printf '#!/bin/sh\nexec gzip "$@"\n' > "$T/bin/pigz"
chmod +x "$T"/bin/*
export NX_BY=$T/by NX_DATA=$T/data NX_W=$T/w NX_D=$T/none NX_SD=$T/sd
D=$T/data; O=$D/noxen-recovery
fails=0
ok() { if eval "$2"; then echo "ok    $1"; else echo "FAIL  $1"; fails=$((fails + 1)); cat "$T/out"; fi; }
nx() { bash "$T/nx" "$@" > "$T/out" 2>&1; R=$?; }

# SYSTEM: a disk image with /boot and the root, as the tablet has it
echo shell > "$T/root/usr/bin/noxen-shell"; echo 'NOXEN_VERSION="1.0.0"' > "$T/root/etc/os-release"; echo "a line" > "$T/root/var/log/noxen-shell.log"
{ printf 'ANDROID!'; head -c 300000 /dev/urandom; } > "$T/boot/boot.img"
truncate -s 96M "$T/by/SYSTEM"
sgdisk -n1:2048:+16M -n2:0:0 "$T/by/SYSTEM" >/dev/null
b2=$(sgdisk -i2 "$T/by/SYSTEM" | sed -n 's/^First sector: \([0-9]*\).*/\1/p')
mke2fs -q -t ext2 -d "$T/boot" -E offset=$((2048 * 512)) "$T/by/SYSTEM" 16M 2>/dev/null
mke2fs -q -t ext4 -O metadata_csum,metadata_csum_seed,orphan_file -d "$T/root" -E offset=$((b2 * 512)) "$T/by/SYSTEM" 70M 2>/dev/null
{ cat "$T/boot/boot.img"; head -c 100000 /dev/zero; } > "$T/by/BOOT"
truncate -s 8M "$T/by/USERDATA"
mkdir -p "$D/noxen-root/home/user/Pictures" "$D/noxen-storage/user" "$D/other"
echo p > "$D/noxen-root/home/user/Pictures/a"; echo h > "$D/noxen-root/home/user/.hidden"; echo m > "$D/noxen-root/home/.noxen-moved"; echo x > "$D/other/keep"; echo s > "$D/noxen-storage/user/f"
ln -s "$D/other" "$D/noxen-root/home/user/link"
cp "$T/by/SYSTEM" "$T/first"

nx status
ok "sees the system and its version" '[ -e $T/w/is.system ] && [ "$(cat $T/w/version)" = 1.0.0 ]'
mkdir -p $O; echo 4 > $O/tries; nx status
ok "says that starts failed" '[ -e $T/w/is.loop ] && [ ! -e $T/w/is.system ]'
echo 'x; rm' > $O/tries; nx status
ok "a damaged count is no loop" '[ ! -e $T/w/is.loop ]'
nx repair
ok "a good system passes" '[ $R = 0 ] && grep -q "the one of this system" $T/out && [ ! -e $O/tries ]'
debugfs -w -R "ssv free_blocks_count 5" "$T/by/SYSTEM?offset=$((b2 * 512))" >/dev/null 2>&1
nx repair
ok "a mistake is mended" '[ $R = 0 ] && grep -q "they are mended" $T/out'
for o in safe:safe-start old-interface:old-interface reset-look:reset-look; do nx ${o%:*}; ok "leaves the order ${o#*:}" '[ $R = 0 ] && [ -e $O/orders/${o#*:} ]'; done
nx snapshot
ok "keeps a snapshot" '[ $R = 0 ] && [ -e $O/snapshots/*/done ]'
cp "$T/by/SYSTEM" "$T/good"; cp "$T/by/BOOT" "$T/goodboot"
nx status; ok "sees the snapshot" '[ -e $T/w/is.snapshot ]'
dd if=/dev/urandom of="$T/by/SYSTEM" bs=1M count=20 conv=notrunc 2>/dev/null; dd if=/dev/urandom of="$T/by/BOOT" bs=1k count=20 conv=notrunc 2>/dev/null
nx status; ok "sees that the system is gone" '[ -e $T/w/is.nosystem ]'
nx repair; ok "does not repair what is not there" '[ $R != 0 ]'
nx bring newest
ok "brings it back byte for byte" '[ $R = 0 ] && cmp -s $T/good $T/by/SYSTEM && cmp -s $T/goodboot $T/by/BOOT'
nx bring before; ok "there is no second one yet" '[ $R != 0 ]'
s=$(ls -d $O/snapshots/*); cp "$s/system.gz" "$T/keep.gz"; printf x | dd of="$s/system.gz" bs=1 seek=5000 conv=notrunc 2>/dev/null
nx bring newest; ok "a damaged one is refused, nothing written" '[ $R != 0 ] && cmp -s $T/good $T/by/SYSTEM'
cp "$T/keep.gz" "$s/system.gz"
mv "$s" $O/snapshots/2020-01-01_00-00; cp -r $O/snapshots/2020-01-01_00-00 $O/snapshots/2020-01-02_00-00; echo mine > $O/snapshots/note
nx snapshot; ok "two stay, the oldest goes" '[ $(ls -d $O/snapshots/*/done | wc -l) = 2 ] && [ ! -e $O/snapshots/2020-01-01_00-00 ] && [ -e $O/snapshots/note ]'
head -c 5000 /dev/urandom | dd of="$T/by/BOOT" conv=notrunc 2>/dev/null
nx boot; ok "puts the system's kernel in BOOT" '[ $R = 0 ] && cmp -s -n $(stat -c %s $T/boot/boot.img) $T/boot/boot.img $T/by/BOOT'
nx report; ok "writes a report" '[ $R = 0 ] && grep -q "a line" $T/sd/report-*'
mkdir -p $D/noxen-root/home/user/.cache/x; echo c > $D/noxen-root/home/user/.cache/x/y; echo "two words" > "$D/noxen-root/home/user/Pictures/b c"
nx space; ok "frees space, no file of the user's" '[ $R = 0 ] && [ -z "$(ls -A $D/noxen-root/home/user/.cache)" ] && [ -e "$D/noxen-root/home/user/Pictures/b c" ]'
nx files-to-card; ok "copies files to the card" '[ $R = 0 ] && cmp -s "$D/noxen-root/home/user/Pictures/b c" "$T/sd/NOXEN-files/Pictures/b c"'
nx files-to-card; ok "but only new ones" 'grep -q "Done: 0 new" $T/out'
nx to-card; ok "copies a snapshot to the card" '[ $R = 0 ] && [ -e $T/sd/NOXEN-snapshot/*/done ]'
nx from-card; ok "not the one that is here already" '[ $R != 0 ]'
n=$(ls -d $O/snapshots/*/ | grep -v 2020 | tail -n 1); mv "$n" "$T/was"
nx from-card; ok "brings one from the card" '[ $R = 0 ] && cmp -s "$T/was/system.gz" "${n}system.gz" && [ -e "${n}done" ]'
n=$(ls -d $O/snapshots/*/ | grep -v 2020 | tail -n 1); rm -r "$n"; c=$(ls -d $T/sd/NOXEN-snapshot/*); printf x | dd of="$c/system.gz" bs=1 seek=5000 conv=notrunc 2>/dev/null
nx from-card; ok "a damaged one is not kept" '[ $R != 0 ] && [ ! -e "$n" ]'
mv "$T/was" "$n"; nx drop; ok "removes the older one" '[ $R = 0 ] && [ $(ls -d $O/snapshots/*/done | wc -l) = 1 ]'
nx health; ok "health says what is missing" 'grep -q "Missing from the system: /sbin/init" $T/out && grep -q "The system: fine" $T/out'
echo 4 > $O/tries; nx fix; ok "fix does it all" '[ $R = 0 ] && [ -e $O/orders/safe-start ] && [ -e $O/orders/old-interface ] && [ ! -e $O/tries ]'
echo 'erase; x' > $O/todo; nx status; ok "sees what the system asked" '[ -e $T/w/is.todo ]'
nx todo; ok "but never erases by asking" '[ $R != 0 ] && [ -e $D/noxen-root/home/user/.hidden ] && [ ! -e $O/todo ]'
echo report > $O/todo; nx todo; ok "does what it may" '[ $R = 0 ] && grep -q "^report ok" $O/last'
mkdir -p "$D/noxen-root/home/user/Down loads"; echo zip > "$D/noxen-root/home/user/Down loads/N 1.zip"
echo install > $O/todo; echo "noxen-root/home/user/Down loads/N 1.zip" > $O/todo-file; nx status
ok "finds the ZIP the system asked for" '[ "$(cat $T/w/todo.zip)" = "$D/noxen-root/home/user/Down loads/N 1.zip" ]'
nx asked; nx status; ok "and takes the wish back" '[ ! -e $T/w/todo.zip ] && [ ! -e $T/w/is.todo ] && [ ! -e $O/todo-file ]'
nx asked-done ok; ok "tells the system how it went" 'grep -q "^install ok 20" $O/last'
for z in ../../x.zip /etc/x.zip "noxen-root/home/user/no.zip" noxen-root/home; do echo install > $O/todo; echo "$z" > $O/todo-file; nx status; ok "not for $z" '[ ! -e $T/w/todo.zip ]'; done
nx todo; ok "says that the file is gone" '[ $R != 0 ] && grep -q "not there any more" $T/out && [ ! -e $O/todo ]'
echo lang=ar > $O/look; nx status; ok "writes its page values, and well" '[ -e $T/w/is.arabic ] && python3 -c "import sys,xml.dom.minidom as m; m.parse(sys.argv[1])" $T/w/live.xml && grep -q "nx_v_ver\" value=\"1.0.0" $T/w/live.xml'
nx messages shell; ok "shows messages" 'grep -q "a line" $T/out'
nx erase
ok "erases the user's files, and only those" '[ $R = 0 ] && [ -z "$(ls -A $D/noxen-root/home/user $D/noxen-storage/user | grep -v : )" ] && [ -e $D/other/keep ] && [ -e $D/noxen-root/home/.noxen-moved ] && [ -d $D/noxen-root/home/user ]'
nx boot-kept; ok "no kernel was kept yet" '[ $R != 0 ]'
{ printf 'ANDROID!'; head -c 250000 /dev/urandom; } > "$T/before.img"; sha256sum < "$T/before.img" > "$T/before.sum"; cp "$T/by/SYSTEM" "$T/sysb"; cp "$T/by/BOOT" "$T/bootb"
printf 'write %s boot-before.img\nwrite %s boot-before.sum\n' "$T/before.img" "$T/before.sum" | debugfs -w -f /dev/stdin "$T/by/SYSTEM?offset=1048576" >/dev/null 2>&1
nx boot-kept; ok "the system's older kernel comes back when none was kept" '[ $R = 0 ] && cmp -s -n 250008 $T/before.img $T/by/BOOT'
cp "$T/bootb" "$T/by/BOOT"; echo x > "$T/x"; printf 'rm boot-before.sum\nwrite %s boot-before.sum\n' "$T/x" | debugfs -w -f /dev/stdin "$T/by/SYSTEM?offset=1048576" >/dev/null 2>&1
nx boot-kept; ok "but not a damaged one" '[ $R != 0 ] && cmp -s $T/bootb $T/by/BOOT'; cp "$T/sysb" "$T/by/SYSTEM"
cp "$T/by/BOOT" "$T/bk"; nx boot-keep; ok "keeps the kernel" '[ $R = 0 ]'
dd if=/dev/urandom of="$T/by/BOOT" bs=1k count=20 conv=notrunc 2>/dev/null; nx boot-keep; ok "but not rubbish" '[ $R != 0 ]'
nx boot-kept; ok "brings the kept kernel back" '[ $R = 0 ] && cmp -s $T/bk $T/by/BOOT'
sleep 61; nx snapshot; nx changed; ok "sees that nothing changed" 'grep -q "Nothing changed" $T/out'
dd if=/dev/urandom of="$T/by/SYSTEM" bs=1M seek=50 count=1 conv=notrunc 2>/dev/null; nx changed; ok "sees what changed" 'grep -q "1 of 6 pieces" $T/out'
nx memory; ok "tests memory" '[ $R = 0 ]'
printf 'lang=ar\nowner=+20 100 <b>"x\n' > $O/look; nx status; ok "the owner's line is made harmless" 'grep -q "value=\"+20 100 bx\"" $T/w/live.xml && [ -e $T/w/is.owner ]'
nx health; ok "leaves what it said for the system" 'grep -q . $O/out.txt && grep -q "^health" $O/last && [ "$(cat $O/recovery)" = 1.0 ]'
# the message window, in Arabic, as the recovery's shell has it: no locale
mkdir -p $T/none; printf '%s\n' 'The system: fine|3|OK1' 'Kept: *, * MB|20|[{2}] {1}' 'could not be mended (*)|0|BAD {1}' > $T/none/messages.ar
printf '%s\n' '+ The system: fine' 'Kept: 2026-1, 95 MB' '! could not be mended (8)' '  40%' 'as it is' > $T/lines
sed -n '/^paint()/,/^}/p' "$T/nx" > $T/paint.sh
LC_ALL=C D=$T/none NX_LANG=ar bash -c ". $T/paint.sh; paint" < $T/lines > $T/out 2>&1
printf '   OK1  ✓\n    [95] 2026-1  ✓\nBAD 8  ✕\n      ■■■■□□□□□□   40%%\nas it is\n' > $T/want
ok "the window's words" 'cmp -s $T/out $T/want'; cmp $T/out $T/want || cat $T/out
LC_ALL=C D=$T/none NX_LANG=en bash -c ". $T/paint.sh; paint" < $T/lines > $T/out 2>&1; ok "and in English" 'head -1 $T/out | grep -q "✓  The system: fine"'
rm -rf $T/none
nx nonsense; ok "refuses what it does not know" '[ $R != 0 ]'

# the boot guard of the system
tr -d '\r' < "$HERE/../noxen-bootguard" > "$T/bg"
export NOXEN_GUARD=$T/guard NOXEN_RUN=$T/orders NOXEN_OLD=$T/bin/pigz
[ -x "$NOXEN_OLD" ] || NOXEN_OLD=$(command -v pigz)
bg() { sh "$T/bg" "$1" > "$T/out" 2>&1; }
mkdir -p "$T/guard/orders"; touch "$T/guard/orders/safe-start"; bg start
ok "passes an order on, once" '[ -e $T/orders/safe-start ] && [ ! -e $T/guard/orders/safe-start ]'
bg start; ok "the next start is a plain one" '[ ! -e $T/orders/safe-start ]'
bg start; ok "three starts change nothing" '[ ! -e $T/orders/old-interface ]'
bg start; ok "the fourth takes the interface before" '[ -e $T/orders/old-interface ]'
bg start; ok "not yet to the recovery" '! grep -q recovery $T/out'
bg start; ok "the sixth goes to the recovery" 'grep -q recovery $T/out'
bg start; ok "but only once" '! grep -q recovery $T/out'
bg good; bg start; ok "a good start begins the count again" '[ "$(cat $T/guard/tries)" = 1 ] && [ ! -e $T/orders/old-interface ]'

echo 8 > $T/guard/tries; touch $T/guard/unguarded; bg start; ok "off: it leaves things alone" '[ ! -e $T/orders/old-interface ] && ! grep -q recovery $T/out'
rm $T/guard/unguarded; echo 0 > $T/guard/tries
mkdir -p $T/wifi; echo k > "$T/wifi/my net"; touch $T/guard/orders/forget-wifi; export NOXEN_WIFI=$T/wifi; bg start
ok "forgets the networks, and keeps them aside" '[ -z "$(ls -A $T/wifi)" ] && [ -e "$T/wifi-before/my net" ]'

echo "failed: $fails"
cd / && rm -rf "${T:?}"
exit $fails

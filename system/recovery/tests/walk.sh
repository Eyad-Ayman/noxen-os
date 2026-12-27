#!/bin/bash
# Walks through the interface on a PC.   walk.sh UI.bin WORKDIR SCRIPT...
# Pictures of the pages go to WORKDIR/pics. See desk.c for the scripts.
set -e
here=$(cd "$(dirname "$0")" && pwd); bin=$1 W=$2; shift 2
mkdir -p "$W/pics" "$W/sbin/nxd"
# the same source; only its places are others, and its clock is the test's
tr -d '\r' < "$here/../ui/nxui.c" | sed -e "s#\"/sbin/sh\"#\"/bin/sh\"#; s#/sbin/unzip#unzip#g; s#/sbin/setprop#$W/sbin/setprop#g; s#/sbin/reboot#/bin/true#g; s#/sbin/nx#$W/sbin/nx#g; s#/tmp/#$W/tmp/#g; s#/data/#$W/data/#g; s#\"/sdcard#\"$W/sdcard#g; s#/twres/#$W/#g; s#execl(\"$W/tmp/nxzip/update-binary\", \"update-binary\",#execl(\"/bin/sh\", \"sh\", \"$W/tmp/nxzip/update-binary\",#" \
	-e 's#^static double now_s(void) {.*#extern double desk_now; static double now_s(void) { return desk_now; }#; s#^static int in\[16\], n_in,#extern int desk_in; static int in[16], n_in,#; s#^static void find_input(void) {#static void find_input(void) { in[n_in++] = desk_in; fcntl(desk_in, F_SETFL, O_NONBLOCK); return;#; s#poll(p, n, rest)#poll(p, n, 0)#; s#usleep(#(void)(#g; s#sleep([0-9]*);#;#g' > "$W/nxui.c"
echo 'int *desk_job = &job_fd;' >> "$W/nxui.c"
c=$(ls /usr/lib/*/libcrypto.so.3 | head -n 1)
gcc -O2 -w -DNDEBUG -o "$W/nxui" "$W/nxui.c" "$here/desk.c" "$c" -lm
tr -d " \r" < "$here/../../../RELEASE" > "$W/sbin/nxd/version"; cp "$bin" "$W/sbin/nxd/ui.bin"; cp "$here/../LICENCES.txt" "$W/licences.txt"
sed -n '/BEGIN/,/END/p' "$here/../../../keys/noxen-os.rsa.pub" | grep -v -- - | tr -d '\r' | base64 -d > "$W/sbin/nxd/noxen.der"
printf '#!/bin/sh\necho "$@" >> %s/props\n' "$W" > "$W/sbin/setprop"
tr -d '\r' < "$here/../overlay/sbin/nx" | sed "s#^\#!/sbin/sh#\#!/bin/bash#" > "$W/sbin/nx.real"
# reading the system is made up here; everything else is the engine itself
cat > "$W/sbin/nx" <<N
#!/bin/bash
export NX_BY=$W/by NX_DATA=$W/data NX_W=$W/tmp/nx NX_D=$W/sbin/nxd NX_SD=$W/sd
[ "\$1" = status ] && { [ -s $W/data/noxen-recovery/pin ] && touch $W/tmp/nx/is.locked || rm -f $W/tmp/nx/is.locked; touch $W/tmp/nx/live.ok; exit 0; }
exec bash $W/sbin/nx.real "\$@"
N
chmod 755 "$W"/sbin/*
for s; do
	n=$(basename "$s" .tap)
	rm -rf "$W/tmp" "$W/props"; mkdir -p "$W/tmp/nx" "$W/sdcard"
	touch "$W"/tmp/nx/{live.ok,is.system,is.snapshot}; cp "$here/live.xml" "$W/tmp/nx/"; : > "$W/props"
	r=0; SCRIPT=$s PICS=$W/pics timeout 60 "$W/nxui" || r=$?
	echo "$n: left with $r $(ls "$W"/tmp/nx/to.* 2>/dev/null | xargs -r -n1 basename) $(tr '\n' ';' < "$W/props" 2>/dev/null)"
done

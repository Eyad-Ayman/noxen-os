#!/bin/bash
# NOXEN OS, all of it, in one file with today's date.
#
#   ./build.sh                       everything from the source here
#   ./build.sh --system FOLDER       with a system that was built before
#                                    (FOLDER: boot.img, <device>.img or .img.zst)
#   ./build.sh --only recovery       the recovery and nothing else (some seconds)
#   ./build.sh --only splash         the start pictures and nothing else
#   ./build.sh --only system         the system and its kernel, no recovery
#   ./build.sh --device NAME         another folder of devices/
#   ./build.sh --kind test           official, test, own or dev (tools/share/number.sh);
#                                    own when nothing is said, test with --share
#   ./build.sh --share               without anything private or locked, to give away
#
# Out comes out/NOXEN-OS-<version>-build<number>-<kind>-<model>-<date>.zip: the system, its kernel
# (boot), the recovery and the start pictures. Install it from the recovery.
#
# What may not lie in this repository is taken from a folder beside it,
# ../noxen-os-private (or NOXEN_PRIVATE_DIR). Without it the file is made too,
# with the system and boot only:
#   recovery/base.img, recovery/tools/, recovery/DejaVuSans.ttf   see system/recovery
#   param/param-original.img, param/param-new.img                 the start pictures
#   noxen-os.rsa      the key that seals the file
#   tablet-id         the tablet's serial number: the file opens on it alone
set -euo pipefail
R=$(cd "$(dirname "$0")" && pwd)
SYSTEM= DEVICE= SHARE= ONLY= KIND= OUT=${NOXEN_OUT:-$R/out}
while [ $# -gt 0 ]; do
	case "$1" in
	--system) SYSTEM=$(realpath "$2"); shift ;;
	--device) DEVICE=$2; shift ;;
	--share) SHARE=1 ;;
	--kind) KIND=$2; shift ;;
	--only) ONLY=${2:-}; shift ;;
	*) sed -n '2,29s/^# \{0,1\}//p' "$0"; exit 1 ;;
	esac
	shift
done
[ -n "$KIND" ] || { KIND=own; [ -z "$SHARE" ] || KIND=test; }
say() { printf '\n\033[1m%s\033[0m\n' "$*"; }
no() { echo "NOT MADE: $*" >&2; exit 1; }
case "$ONLY" in ''|recovery|splash|system) ;; *) no "--only takes recovery, splash or system" ;; esac
want() { [ -z "$ONLY" ] || [ "$ONLY" = "$1" ]; }
# one device: no need to name it
[ -n "$DEVICE" ] || { set -- "$R"/devices/*/image.conf; [ $# = 1 ] || no "name one with --device: $(cd "$R/devices" && echo */)"; DEVICE=$(basename "$(dirname "$1")"); }
D=$R/devices/$DEVICE; [ -s "$D/image.conf" ] || no "devices/$DEVICE has no image.conf"
. <(tr -d '\r' < "$D/image.conf")
V=$(tr -d ' \r\n' < "$R/RELEASE"); P=${NOXEN_PRIVATE_DIR:-$R/../noxen-os-private}; X=$R/tools/share
[ -z "$SHARE" ] || P=/nowhere
W=$(mktemp -d "${TMPDIR:-/tmp}/noxen-build.XXXXXX"); trap 'rm -rf "${W:?}"' EXIT
mkdir -p "$OUT"
# the scripts may have come through Windows
cp -r "$R/tools" "$R/system" "$R/keys" "$R/LICENSE" "$R/NOTICE" "$R/RELEASE" "$W/"; X=$W/tools/share
find "$X" "$W/system/recovery" -type f \( -name '*.sh' -o -name 'update-*' -o -path '*/sbin/*' \) -exec sed -i 's/\r$//' {} +

T=$(date +%Y-%m-%d)
[ -s "$P/noxen-os.rsa" ] && export NOXEN_KEY=$P/noxen-os.rsa
if want system; then
say "The system and its kernel ($DEVICE)"
if [ -z "$SYSTEM" ]; then
	mkdir -p "$R/prebuilt"; bash "$X/number.sh" "$KIND" > "$W/build"; cp "$W/build" "$R/prebuilt/build"; sh "$D/build-shell.sh" "$R/prebuilt/noxen-shell-aarch64"
	SYSTEM=$W/system-out; NOXEN_OUT=$SYSTEM "$D/build.sh"
fi
if [ -n "$SHARE" ] || [ ! -e "$SYSTEM/PRIVATE" ]; then unset NOXEN_PRIVATE; else export NOXEN_PRIVATE=1; fi
bash "$X/make-share.sh" "$SYSTEM" "$W/full.zip"
fi

rec=- spl=- open=
if ! want recovery; then :
elif [ -s "$P/recovery/base.img" ]; then
	say "The recovery"
	b=$P/recovery
	bash "$W/system/recovery/ui/make.sh" "$b/base.img" "${NOXEN_SYSROOT:-$R/sysroot-aarch64}" "$W/ui"
	py=python3; at() { echo "$1"; }
	# pictures are drawn with Pillow: Windows' own Python will do as well
	if ! python3 -c 'import PIL, numpy' 2>/dev/null; then py=python.exe; at() { wslpath -w "$1"; }; command -v python.exe >/dev/null || no "python3 needs Pillow and numpy"; fi
	$py -B "$(at "$W/system/recovery/draw_art.py")" "$(at "$W")/art"
	mkdir "$W/fonts"; cp "$b"/fonts/*.ttf "$W/fonts/"
	$py -B "$(at "$W/system/recovery/ui/assets.py")" "$(at "$W/art")" "$(at "$W/fonts")" "$(at "$b/DejaVuSans.ttf")" "$(at "$W/ui")/ui.bin"
	$py -B "$(at "$W/system/recovery/build.py")" "$(at "$b/base.img")" "$(at "$b/tools")" "$(at "$b/DejaVuSans.ttf")" "$(at "$W")/recovery.img" "$(at "$W/art")" "$(at "$W/ui/nxui")"
	bash "$X/make-recovery-zip.sh" "$W/recovery.img" "NOXEN Recovery" "$W/recovery.zip"; rec=$W/recovery.zip open=$W/ui/nxopen
else [ -z "$ONLY" ] || no "$P/recovery/base.img is not there (see system/recovery/README.md)"; say "No recovery: $P/recovery/base.img is not there"; fi

if ! want splash; then :
elif [ -s "$P/param/param-new.img" ]; then
	say "The start pictures"
	bash "$X/make-splash.sh" "$P/param/param-original.img" "$P/param/param-new.img" "NOXEN" "$W/splash.zip"; spl=$W/splash.zip
else [ -z "$ONLY" ] || no "$P/param/param-new.img is not there"; say "No start pictures"; fi

# one part by itself: its own small ZIP, which any recovery can install
if [ "$ONLY" = recovery ] || [ "$ONLY" = splash ]; then
	n=Recovery; [ "$ONLY" = splash ] && n=Splash
	f=$OUT/NOXEN-$n-$V-$MODEL-$T.zip
	[ -z "${NOXEN_KEY:-}" ] || python3 -I "$X/seal.py" "$NOXEN_KEY" "$W/$ONLY.zip"
	mv "$W/$ONLY.zip" "$f"; (cd "$OUT" && sha256sum "$(basename "$f")" | tee "$(basename "$f").sha256")
	exit 0
fi

say "One file"
# the build's own number and kind, as the system in it says
b=$(unzip -p "$W/full.zip" facts | sed -n 's/^build_number=//p; s/^build_kind=//p' | paste -sd- -)
f=$OUT/NOXEN-OS-$V-${b:+build$b-}$MODEL-$T.zip
[ -z "$SHARE" ] || f=${f%.zip}-share.zip
if [ -s "$P/tablet-id" ] && [ -n "$open" ]; then NOXEN_LOCK=$(tr -d ' \r\n' < "$P/tablet-id") NOXEN_OPEN=$open; export NOXEN_LOCK NOXEN_OPEN; fi
bash "$X/make-all.sh" "$W/full.zip" "$rec" "$spl" "$W/all.zip"
[ -z "${NOXEN_KEY:-}" ] || python3 -I "$X/seal.py" --check "$W/keys/noxen-os.rsa.pub" "$W/all.zip"
mv "$W/all.zip" "$f"; (cd "$OUT" && sha256sum "$(basename "$f")" | tee "$(basename "$f").sha256")
echo; echo "system, boot$([ "$rec" = - ] || echo ', recovery')$([ "$spl" = - ] || echo ', start pictures'); $([ -n "${NOXEN_KEY:-}" ] && echo sealed || echo 'not sealed'), $([ -n "${NOXEN_LOCK:-}" ] && echo 'locked for one tablet' || echo 'opens on every SM-T585')"

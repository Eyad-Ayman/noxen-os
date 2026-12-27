#!/bin/bash
# One ZIP for each tester: it opens only on that person's tablet, and says
# whose it is while it installs.
#   tools/share/testers.sh LIST FULL.zip OUT-FOLDER
#   tools/share/testers.sh number OUT.zip
# LIST: "NOXEN-NUMBER name" a line (# for a remark). FULL.zip comes from
# make-share.sh, out of a clean build, never from somebody's tablet.
# "number" makes the small ZIP that only shows a tablet's NOXEN number, for a
# tester who has no NOXEN OS yet. It writes nothing.
#   NOXEN_OPEN=nxopen   the program that opens a locked ZIP (open/nxopen.c)
#   NOXEN_KEY=...rsa    seal them (seal.py)
set -eu
H=$(cd "$(dirname "$0")" && pwd)
no() { echo "NOT MADE: $*" >&2; exit 1; }
if [ "${1:-}" = number ]; then
	T=$(mktemp -d /tmp/noxen-number.XXXXXX); trap 'rm -rf "${T:?}"' EXIT
	{
		printf '#!/sbin/sh\n# NOXEN OS, GPLv3: shows the NOXEN number of this tablet, changes nothing\nOUT=$2\n'
		printf 'say() { printf "ui_print %%s\\nui_print\\n" "$*" >> "/proc/self/fd/$OUT"; }\n'
		tr -d '\r' < "$H/update-binary" | sed -n '/^number() {/,/^}/p'
		printf 'n=$(number)\nsay " "; say "The NOXEN number of this tablet:"; say " "; say "      ${n:-not found}"; say " "; say "Send it to get your test build."\n'
	} > "$T/u"
	python3 -I - "$T/u" "$2" <<'P'
import sys, zipfile
with zipfile.ZipFile(sys.argv[2], "w", zipfile.ZIP_DEFLATED) as z:
    for n, d in (("update-binary", open(sys.argv[1], "rb").read()), ("updater-script", b"# the update-binary does it all\n")):
        i = zipfile.ZipInfo("META-INF/com/google/android/" + n, (2026, 1, 1, 0, 0, 0)); i.external_attr = 0o755 << 16; i.compress_type = zipfile.ZIP_DEFLATED
        z.writestr(i, d)
P
	echo "made: $2"; exit
fi
L=${1:?LIST} F=${2:?FULL.zip} O=${3:?OUT-FOLDER}
[ -s "${NOXEN_OPEN:-}" ] || no "NOXEN_OPEN is not there"
f=$(unzip -p "$F" facts)
case "$f" in *recovery_size=* | *pictures=* | *locked=*) no "$F holds Samsung's files or is locked already: give the ZIP of make-share.sh" ;; esac
mkdir -p "$O"; made=0; b=$(echo "$f" | sed -n 's/^build_number=//p')
while read -r n who <&3; do
	case "$n" in "" | "#"*) continue ;; esac
	n=$(echo "$n" | tr a-f A-F)
	echo "$n" | grep -qxE '[0-9A-F]{4}-[0-9A-F]{4}-[0-9A-F]{4}' || no "\"$n\" is not a NOXEN number"
	[ -n "$who" ] || no "$n has no name"
	made=$((made + 1))
	NOXEN_LOCK=$n NOXEN_FOR=$who NOXEN_COPY=$made "$H/make-all.sh" "$F" - - "$O/NOXEN-test-${b:+build$b-}$(echo "$who" | tr -c 'A-Za-z0-9\n' -).zip" < /dev/null
	# whose copy is which, to tell a leaked one by its number
	printf '%s\t%s\t%s\t%s\n' "$(echo "$f" | sed -n 's/^build_serial=//p')" "$made" "$n" "$who" >> "$O/copies.tsv"
done 3< <(tr -d '\r' < "$L"; echo)
echo "$made made. For an update only they see, in the update's manifest:"
echo "\"only\": [$(tr -d '\r' < "$L" | awk '!/^#/ && NF { printf "%s\"%s\"", s, toupper($1); s = ", " }')]"

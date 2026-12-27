#!/bin/bash
# A number for a build, one more than the last, and what the build is.
#   tools/share/number.sh KIND > build          a new number
#   tools/share/number.sh --list                every build so far
#   tools/share/number.sh --check SERIAL        is it typed right, and which one
# KIND: official  given to everybody
#       test      tried out before it is given: things may still go wrong
#       own       for the owner's tablet, with files that are not to be shared
#       dev       made while working, no promise at all
# The file goes into the system as /usr/share/noxen/build (Settings > About,
# the recovery and the installing ZIP read it there). The serial number is
#   NX-<version>-<kind's letter>-<number>-<date>-<check>
# where the check comes from the rest: a slip in a serial is noticed.
# The numbers are kept in ../noxen-os-private/builds.tsv (or
# NOXEN_PRIVATE_DIR); NOXEN_BUILD_NUMBER gives one from outside (CI).
set -eu
R=$(cd "$(dirname "$0")/../.." && pwd); P=${NOXEN_PRIVATE_DIR:-$R/../noxen-os-private}; L=$P/builds.tsv
check() { printf 'noxen-build:%s' "$1" | sha256sum | cut -c1-4 | tr a-f A-F; }
case "${1:-}" in
--list) [ -s "$L" ] && column -t -s "$(printf '\t')" < "$L" || echo "none yet"; exit 0 ;;
--check)
	s=$(echo "${2:-}" | tr -d ' \r\n' | tr a-z A-Z)
	[ "${s##*-}" = "$(check "${s%-*}")" ] || { echo "not a NOXEN serial number, or a letter of it is wrong"; exit 1; }
	echo "right"; [ ! -s "$L" ] || grep -F "$s" "$L" || echo "but not in $L"; exit 0 ;;
official) k=R ;; test) k=T ;; own) k=P ;; dev) k=D ;;
*) sed -n '2,18s/^# \{0,1\}//p' "$0" >&2; exit 1 ;;
esac
v=$(tr -d ' \r\n' < "$R/RELEASE"); d=${NOXEN_BUILD_DATE:-$(date +%Y-%m-%d)}
if [ -n "${NOXEN_BUILD_NUMBER:-}" ]; then n=$NOXEN_BUILD_NUMBER
else
	mkdir -p "$P"
	n=$(($(tail -n 1 "$L" 2>/dev/null | cut -f1 | grep -xE '[0-9]+' || echo 0) + 1))
fi
s=NX-$v-$k-$(printf %04d "$n")-$(echo "$d" | sed 's/^..//; s/-//g'); s=$s-$(check "$s")
[ -n "${NOXEN_BUILD_NUMBER:-}" ] || printf '%s\t%s\t%s\t%s\t%s\n' "$n" "$1" "$v" "$d" "$s" >> "$L"
printf 'number=%s\nkind=%s\nversion=%s\ndate=%s\nserial=%s\n' "$n" "$1" "$v" "$d" "$s"

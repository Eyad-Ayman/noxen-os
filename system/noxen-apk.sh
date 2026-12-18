# NOXEN OS: Linux programs from the terminal, as on any Linux.
#   apk add gimp        install (asks for your password)
#   apk del gimp        remove
#   apk search paint    look for a program
#   apt install gimp    the same words as Debian and Ubuntu work too
# A program with a window shows up on the home by itself.
# A bare "apk upgrade" is stopped: it would swap the tablet's own kernel
# and system for other builds. NOXEN updates come as NOXEN updates;
# "apk upgrade <name>" updates one program.

noxen_root() {
	if [ "$(id -u)" = 0 ]; then "$@"; else sudo "$@"; fi
}

apk() {
	case "$1" in
	upgrade)
		if [ $# -le 1 ] || [ "$2" = "-a" ] || [ "$2" = "--available" ]; then
			echo "NOXEN: a full upgrade would replace the tablet's kernel and system."
			echo "Update one program with: apk upgrade <name>"
			return 1
		fi
		noxen_root /sbin/apk "$@" ;;
	add|del|fix|update|cache)
		noxen_root /sbin/apk "$@" ;;
	*)
		/sbin/apk "$@" ;;
	esac
}

apt() {
	cmd=$1
	[ $# -gt 0 ] && shift
	case "$cmd" in
	install) apk add "$@" ;;
	remove|purge|autoremove) apk del "$@" ;;
	update) apk update ;;
	upgrade|full-upgrade|dist-upgrade) apk upgrade "$@" ;;
	search) apk search "$@" ;;
	show) apk info -a "$@" ;;
	list) apk info ;;
	*) echo "apt: try apt install, remove, search, update or show" ;;
	esac
}
alias apt-get=apt

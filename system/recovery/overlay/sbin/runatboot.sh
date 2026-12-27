#!/sbin/sh
# before the first page: what it shows about the system
[ -e /tmp/nx/live.ok ] || /sbin/nx status > /tmp/nx-status.log 2>&1
exit 0

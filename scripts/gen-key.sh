#!/bin/sh
# Genera la coppia di chiavi che firma i pacchetti OTA. Da lanciare UNA volta.
# La pubblica va nel repo (keys/), la privata SOLO nel secret GitHub NOXEN_APK_KEY.
set -eu
cd "$(dirname "$0")/.."
[ -f keys/noxen-os.rsa.pub ] && { echo "keys/noxen-os.rsa.pub esiste già, non la rigenero"; exit 1; }
umask 077
openssl genrsa -out noxen-os.rsa 4096
openssl rsa -in noxen-os.rsa -pubout -out keys/noxen-os.rsa.pub
echo
echo "Fatto. Ora:"
echo "  1. gh secret set NOXEN_APK_KEY < noxen-os.rsa"
echo "  2. git add keys/noxen-os.rsa.pub && git commit"
echo "  3. conserva noxen-os.rsa offline e cancellalo da qui"

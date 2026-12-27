#!/bin/sh
# Build postmarketOS for the Galaxy Tab A 10.1 LTE (samsung-gtaxllte) with
# this folder's kernel and device packages: plain console, or NOXEN OS.
# Runs in GitHub Actions (.github/workflows/gtaxllte.yml) or on any Linux PC.
#
# Inputs:
#   NOXEN_OUT       where to put the results (default: <repo>/out-gtaxllte)
#   PMOS_PASSWORD   password of the "user" account on the tablet
#   PMOS_SSH_KEYS   optional: glob of ssh public keys for "user" (NOXEN OS
#                   runs dropbear with keys only, no password logins)
#   NOXEN_UI        console (default) or noxen: the NOXEN OS shell, from
#                   <repo>/prebuilt/noxen-shell-aarch64 (build-shell.sh)
#
# Output in $NOXEN_OUT:
#   boot.img                  kernel + initramfs + DT image, for the BOOT partition
#   samsung-gtaxllte.img.zst  root filesystem image
#   SHA256SUMS
set -eu

DEVICE_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$DEVICE_DIR/../.." && pwd)"
NOXEN_OUT="${NOXEN_OUT:-$REPO_ROOT/out-gtaxllte}"
: "${PMOS_PASSWORD:?set PMOS_PASSWORD}"
PMB_VERSION="${PMB_VERSION:-3.13.0}"
NOXEN_UI="${NOXEN_UI:-noxen}"

export PATH="$HOME/.local/bin:$PATH"
if ! command -v pmbootstrap >/dev/null; then
	git clone --depth 1 --branch "$PMB_VERSION" \
		https://gitlab.postmarketos.org/postmarketOS/pmbootstrap.git "$HOME/pmbootstrap"
	mkdir -p "$HOME/.local/bin"
	ln -sf "$HOME/pmbootstrap/pmbootstrap.py" "$HOME/.local/bin/pmbootstrap"
fi

# Defaults everywhere; the device is set below, once its package is in pmaports
yes '' | pmbootstrap init >/dev/null
APORTS="$(pmbootstrap config aports)"

# pmbootstrap wants the folder named like the package: our kernel replaces
# pmaports' linux-postmarketos-exynos7870 folder
KDIR="$APORTS/device/testing/linux-postmarketos-exynos7870"
rm -rf "$APORTS/device/testing/device-samsung-gtaxllte" "$APORTS/device/testing/libcamera" "$APORTS/device/testing/mesa" "$KDIR"
cp -r "$DEVICE_DIR/pmaports/device-samsung-gtaxllte" "$APORTS/device/testing/"
# libcamera with the Exynos7870 camera patch, in place of pmaports' own
# temp/libcamera (same version, pkgrel 100 beats its binary package)
rm -rf "$APORTS/temp/libcamera"
cp -r "$DEVICE_DIR/pmaports/libcamera" "$APORTS/device/testing/"
# mesa with the panfrost BO cache cap (LineageOS), pkgrel 100 over Alpine's:
# only with NOXEN_MESA=1. Alpine's mesa needs rustc, which the aarch64 build
# chroot lacked, and it builds for hours under qemu (build 37 failed, 12/12)
[ "${NOXEN_MESA:-0}" = 1 ] && cp -r "$DEVICE_DIR/pmaports/mesa" "$APORTS/device/testing/"
mkdir -p "$KDIR"
cp "$DEVICE_DIR/kernel/"* "$KDIR/"

pmbootstrap config device samsung-gtaxllte
# Packages signed with the NOXEN OS key (NOXEN_APK_KEY, a GitHub secret), so
# the OTA repository verifies on the tablet; without it a throwaway test key
WORK="$(pmbootstrap config work)"
mkdir -p "$WORK/config_abuild" "$WORK/config_apk_keys"
if [ -n "${NOXEN_APK_KEY:-}" ]; then
	printf '%s\n' "$NOXEN_APK_KEY" > "$WORK/config_abuild/noxen-os.rsa"
	cp "$REPO_ROOT/keys/noxen-os.rsa.pub" "$WORK/config_abuild/noxen-os.rsa.pub"
	cp "$REPO_ROOT/keys/noxen-os.rsa.pub" "$WORK/config_apk_keys/noxen-os.rsa.pub"
	echo 'PACKAGER_PRIVKEY="/home/pmos/.abuild/noxen-os.rsa"' > "$WORK/config_abuild/abuild.conf"
	chmod 600 "$WORK/config_abuild/noxen-os.rsa"
	sudo chown -R 12345:12345 "$WORK/config_abuild" 2>/dev/null || true
else
	echo "warning: NOXEN_APK_KEY not set, packages signed with a test key" >&2
fi
pmbootstrap build --arch aarch64 libcamera
[ "${NOXEN_MESA:-0}" = 1 ] && pmbootstrap build --arch aarch64 mesa
if [ "$NOXEN_UI" = noxen ]; then
	# The NOXEN OS packages as the release builds them, with the aarch64 shell
	# cross-compiled beforehand (the APKBUILD installs prebuilt/noxen-shell-$CARCH)
	test -x "$REPO_ROOT/prebuilt/noxen-shell-aarch64" || { echo "run build-shell.sh first" >&2; exit 1; }
	VER="$(tr -d ' \n' < "$REPO_ROOT/RELEASE")"
	rm -rf "$APORTS/noxen"; mkdir -p "$APORTS/noxen"
	cp -r "$REPO_ROOT/packaging/noxen-shell" "$REPO_ROOT/packaging/postmarketos-ui-noxen" "$APORTS/noxen/"
	sed -i "s/^pkgver=.*/pkgver=$VER/" "$APORTS/noxen/noxen-shell/APKBUILD" "$APORTS/noxen/postmarketos-ui-noxen/APKBUILD"
	# --add-file takes the last --prefix before it plus the file's basename
	(cd "$REPO_ROOT" && git archive --format=tar.gz \
		--prefix="noxen-os-$VER/prebuilt/" --add-file=prebuilt/noxen-shell-aarch64 $([ -f prebuilt/build ] && echo --add-file=prebuilt/build) \
		--prefix="noxen-os-$VER/" -o "$APORTS/noxen/noxen-shell/noxen-os-$VER.tar.gz" HEAD)
	cp "$REPO_ROOT/keys/noxen-os.rsa.pub" "$APORTS/noxen/postmarketos-ui-noxen/"
	pmbootstrap checksum noxen-shell postmarketos-ui-noxen
	# The prebuilt shell can change while RELEASE (pkgver) stays the same:
	# without --force pmbootstrap would keep an older noxen-shell package
	pmbootstrap build --force --arch aarch64 noxen-shell
	pmbootstrap config ui noxen
else
	pmbootstrap config ui console
fi
pmbootstrap config hostname gtaxllte
if [ -n "${PMOS_SSH_KEYS:-}" ]; then
	pmbootstrap config ssh_keys True
	pmbootstrap config ssh_key_glob "$PMOS_SSH_KEYS"
fi
# openrc: its initramfs is far smaller than systemd's, and boot.img must fit BOOT
pmbootstrap config service_manager openrc

pmbootstrap install --password "$PMOS_PASSWORD"
# the NOXEN OS packages, for the OTA repository
mkdir -p "$NOXEN_OUT/ota"
find "$WORK/packages" -name "noxen-*.apk" -o -name "postmarketos-ui-noxen-*.apk" -o -name "device-samsung-gtaxllte-*.apk" | xargs -r cp -t "$NOXEN_OUT/ota/"
# signed index of the OTA repository (apk on the tablet checks it with keys/noxen-os.rsa.pub)
if [ -n "${NOXEN_APK_KEY:-}" ]; then
	sudo rm -rf "$WORK/chroot_native/tmp/ota" && sudo cp -r "$NOXEN_OUT/ota" "$WORK/chroot_native/tmp/ota"
	pmbootstrap chroot --add=abuild,apk-tools -- sh -c 'cd /tmp/ota && apk index --allow-untrusted -o APKINDEX.tar.gz *.apk && abuild-sign -k /home/pmos/.abuild/noxen-os.rsa APKINDEX.tar.gz'
	sudo cp "$WORK/chroot_native/tmp/ota/APKINDEX.tar.gz" "$NOXEN_OUT/ota/"
fi
pmbootstrap export /tmp/pmos-export

mkdir -p "$NOXEN_OUT"
cp -L /tmp/pmos-export/boot.img "$NOXEN_OUT/boot.img"

# The tablet's BOOT partition (mmcblk0p9) is 32 MiB: never ship a bigger boot.img
BOOT_MAX=33554432
BOOT_SIZE=$(stat -c %s "$NOXEN_OUT/boot.img")
echo "boot.img: $BOOT_SIZE bytes (BOOT partition: $BOOT_MAX)"
if [ "$BOOT_SIZE" -gt "$BOOT_MAX" ]; then
	echo "ERROR: boot.img is bigger than the BOOT partition" >&2
	exit 1
fi
zstd -19 -T0 -f -o "$NOXEN_OUT/samsung-gtaxllte.img.zst" /tmp/pmos-export/samsung-gtaxllte.img
cd "$NOXEN_OUT" && sha256sum boot.img samsung-gtaxllte.img.zst > SHA256SUMS
ls -l "$NOXEN_OUT"

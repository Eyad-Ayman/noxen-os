# in an Alpine 3.25 aarch64 container, the repository at /w
P=/w/devices/samsung-gtaxllte/pmaports/mesa
apk add --no-progress build-base bison flex cbindgen elfutils-dev eudev-dev expat-dev \
	gettext glslang-dev libdisplay-info-dev libdrm-dev libxdamage-dev libxshmfence-dev \
	libx11-dev libxfixes-dev libxml2-dev libxrandr-dev libxxf86vm-dev llvm23-dev \
	clang23-dev libclc-dev rust rust-bindgen spirv-llvm-translator-dev meson \
	py3-cparser py3-mako py3-packaging py3-yaml python3 wayland-dev wayland-protocols \
	xorgproto zlib-dev zstd-dev linux-headers curl xz patch
V=$(sed -n 's/^pkgver=//p' $P/APKBUILD)
R=$(sed -n 's/^pkgrel=//p' $P/APKBUILD)
mkdir /b; cd /b
# the source and the patches are the ones the package names, checksums and all
grep -oE "^[0-9a-f]{128}  .*" $P/APKBUILD > all.sums
curl -fsSLO "https://mesa.freedesktop.org/archive/mesa-$V.tar.xz"
cp $P/*.patch .
grep -E "  (mesa-$V.tar.xz|.*\.patch)$" all.sums | tee use.sums
sha512sum -c use.sums
tar xf "mesa-$V.tar.xz"; cd "mesa-$V"
for p in $(sed -n '/^source="/,/"$/p' $P/APKBUILD | grep -oE "[^[:space:]]+\.patch"); do
	patch -p1 -i "/b/$p"
done
export CFLAGS="-O2 -g1 -mcpu=cortex-a53" CXXFLAGS="-O2 -g1 -mcpu=cortex-a53"
export PATH="$PATH:/usr/lib/llvm23/bin"
meson setup output --prefix=/usr --libdir=lib --buildtype=plain \
	-Db_ndebug=true -Db_lto=false -Dallow-kcmp=enabled -Dexpat=enabled \
	-Dshader-cache=enabled -Dxlib-lease=enabled -Dxmlconfig=enabled -Dzstd=enabled \
	-Dbuild-tests=false -Ddri-drivers-path=/usr/lib/dri \
	-Dgallium-drivers=panfrost,llvmpipe -Dvulkan-drivers= \
	-Dplatforms=x11,wayland -Dllvm=enabled -Dshared-llvm=enabled -Dgbm=enabled \
	-Dglx=dri -Dopengl=true -Dgles1=enabled -Dgles2=enabled -Degl=enabled \
	-Dgallium-rusticl=false -Dvideo-codecs=all
meson compile -C output
DESTDIR=/b/pkg meson install --no-rebuild -C output > /dev/null
cd /b/pkg/usr/lib
strip --strip-unneeded libgallium-*.so
cp -a libgallium-*.so libEGL* libgbm* /w/out/ 2>/dev/null || true
mkdir -p /w/out/gbm; cp -a gbm/* /w/out/gbm/
echo "mesa $V-r$R" > /w/out/VERSION
ls -lR /w/out

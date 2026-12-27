#!/bin/sh
# Cross-compile the NOXEN OS shell for the Galaxy Tab A 10.1 LTE (aarch64
# musl, Cortex-A53) on an x86 Linux PC or CI runner, the way
# With the Skia renderer
# (Ganesh GLES on panfrost, built from source by skia-bindings) unless
# NOXEN_SHELL_FEATURES says otherwise (device: FemtoVG and software only).
#
# Usage: build-shell.sh OUT        (OUT: path of the noxen-shell binary)
# Needs: rustup target aarch64-unknown-linux-musl, sudo for the sysroot.
set -eu
OUT=$(realpath -m "$1")
DEVICE_DIR="$(cd "$(dirname "$0")" && pwd)"
REPO_ROOT="$(cd "$DEVICE_DIR/../.." && pwd)"
S="${NOXEN_SYSROOT:-$REPO_ROOT/sysroot-aarch64}"
T=aarch64-alpine-linux-musl

# Alpine edge aarch64 sysroot with the libraries the shell links to
if [ ! -d "$S/usr/lib" ]; then
	sudo apt-get update -qq
	sudo apt-get install -y -qq clang lld llvm libclang-dev pkg-config python3 file
	M=https://dl-cdn.alpinelinux.org/alpine/edge
	APK=$(curl -fsSL "$M/main/x86_64/" | grep -o 'apk-tools-static-[0-9][^"]*\.apk' | head -1)
	curl -fsSL "$M/main/x86_64/$APK" | tar -xz -C /tmp sbin/apk.static 2>/dev/null || true
	mkdir -p "$S"
	sudo /tmp/sbin/apk.static --arch aarch64 -X $M/main -X $M/community -U --allow-untrusted \
		--root "$S" --initdb --no-scripts add musl-dev gcc g++ libgcc libstdc++-dev eudev-dev \
		libinput-dev libdrm-dev mesa-dev libxkbcommon-dev fontconfig-dev freetype-dev libseat-dev \
		gstreamer-dev gst-plugins-base-dev
	sudo chown -R "$(id -u):$(id -g)" "$S"
	# the gcc install dir under the names cc-rs / clang ask for
	G=$(ls -d "$S"/usr/lib/gcc/*/ | head -1)
	for t in aarch64-unknown-linux-musl aarch64-linux-musl; do
		[ -e "$S/usr/lib/gcc/$t" ] || ln -s "$(basename "$G")" "$S/usr/lib/gcc/$t"
	done
fi

# GitHub's Ubuntu 24.04 has clang 18, which misses the sysroot's GCC 15 and
# compiles Skia against the runner's own C++ headers (chrono.h errors).
# clang 21, as on the PCs that build it, finds the right ones
if [ "${GITHUB_ACTIONS:-}" = true ] && ! clang --version 2>/dev/null | grep -qE 'version (2[1-9]|[3-9][0-9])\.'; then
	curl -fsSL https://apt.llvm.org/llvm.sh -o /tmp/llvm.sh
	sudo bash /tmp/llvm.sh 21
	sudo apt-get install -y -qq libclang-21-dev llvm-21
	for t in clang clang++ ld.lld lld llvm-ar llvm-strip llvm-config; do
		sudo ln -sf "/usr/bin/$t-21" "/usr/local/bin/$t"
	done
	export LIBCLANG_PATH=/usr/lib/llvm-21/lib
	hash -r
	clang --version | head -1
fi

# skia-bindings calls clang++ --target=aarch64-unknown-linux-musl itself:
# the libstdc++ target headers under that name too
for d in "$S"/usr/include/c++/*/; do
	[ -e "$d/aarch64-unknown-linux-musl" ] || ln -s aarch64-alpine-linux-musl "$d/aarch64-unknown-linux-musl"
done

# clang wrappers with our triple and sysroot (cc-rs adds its own --target)
# C++: the sysroot's libstdc++ headers, named outright. Without them clang can
# take the build machine's own (/usr/include/c++/13 on GitHub: chrono.h errors)
# A smaller program that does the same: functions with the same code are kept
# once (the interface's generated code has many), and the table of addresses to
# set at the start is packed (musl reads that since 1.2.4)
LD_SMALL="-Wl,--icf=safe -Wl,--pack-dyn-relocs=relr"
CXXV=$(ls -d "$S"/usr/include/c++/*/ | head -1); CXXV=${CXXV%/}
CXXI="-nostdinc++ -isystem $CXXV -isystem $CXXV/$T -isystem $CXXV/backward"
for c in clang clang++; do
	r=$(command -v $c)
	o=/tmp/cc-aarch64; X=""
	[ $c = clang++ ] && o=/tmp/cxx-aarch64 && X="$CXXI"
	cat > $o <<EOF
#!/bin/sh
for a do shift; case "\$a" in --target=*|-march=*|-mcpu=*) ;; *) set -- "\$@" "\$a" ;; esac; done
exec $r --target=$T --sysroot=$S -mcpu=cortex-a53 -fuse-ld=lld -Wno-unused-command-line-argument $LD_SMALL $X "\$@"
EOF
	chmod +x $o
done
export CC_aarch64_unknown_linux_musl=/tmp/cc-aarch64
export CXX_aarch64_unknown_linux_musl=/tmp/cxx-aarch64
# skia-bindings compiles Skia with $CLANGCC / $CLANGCXX: the same wrappers,
# under the bare names clang and clang++ (Skia's gn takes the compiler for
# clang only when it is called exactly that)
mkdir -p /tmp/noxen-cc
ln -sf /tmp/cc-aarch64 /tmp/noxen-cc/clang
ln -sf /tmp/cxx-aarch64 /tmp/noxen-cc/clang++
export PATH="/tmp/noxen-cc:$PATH" CLANGCC=clang CLANGCXX=clang++
export AR_aarch64_unknown_linux_musl=llvm-ar
export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_MUSL_LINKER=/tmp/cc-aarch64
export RUSTFLAGS="-C target-feature=-crt-static -C target-cpu=cortex-a53"
export PKG_CONFIG_ALLOW_CROSS=1 PKG_CONFIG_SYSROOT_DIR=$S
export PKG_CONFIG_LIBDIR=$S/usr/lib/pkgconfig:$S/usr/share/pkgconfig
export BINDGEN_EXTRA_CLANG_ARGS="--target=$T --sysroot=$S"
# skia-bindings: the wrappers already carry target and sysroot
export SDKTARGETSYSROOT=$S

# NOXEN_CRATE / NOXEN_BIN: another shell crate
CRATE=${NOXEN_CRATE:-noxen-shell}
BIN=${NOXEN_BIN:-noxen-shell}
cd "$REPO_ROOT/$CRATE"
cargo build --release --target aarch64-unknown-linux-musl --no-default-features --features "${NOXEN_SHELL_FEATURES:-device-skia}" --bin "$BIN"
cp "${CARGO_TARGET_DIR:-target}/aarch64-unknown-linux-musl/release/$BIN" "$OUT"
llvm-strip "$OUT"
file "$OUT"

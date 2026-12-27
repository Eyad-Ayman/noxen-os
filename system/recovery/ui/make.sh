#!/bin/bash
# Compiles the recovery's interface.   make.sh BASE.img SYSROOT OUTDIR
# BASE     the recovery image; its own libraries are what it is linked with
# SYSROOT  the headers of an aarch64 musl (Alpine): only the kernel's own
#          structures are used, they are the same there and in the recovery
set -e
here=$(cd "$(dirname "$0")" && pwd)
base=$1 root=$2 out=$3
[ -s "$base" ] && [ -d "$root/usr/include" ] && [ -n "$out" ] || { sed -n 2,5p "$0"; exit 1; }
mkdir -p "$out/lib"
python3 -I - "$here/.." "$base" "$out/lib" <<'P'
import lzma, os, sys
sys.path.insert(0, sys.argv[1]); sys.dont_write_bytecode = True
import build
have = {e[0]: e[2] for e in build.read_cpio(lzma.decompress(build.parts(open(sys.argv[2], "rb").read())[2][1]))}
for n in ("libminuitwrp.so", "libc.so", "libm.so", "libcrypto.so"):
    open(os.path.join(sys.argv[3], n), "wb").write(have["sbin/" + n])
P
inc="-nostdinc -isystem $(clang -print-resource-dir)/include -isystem $root/usr/include -idirafter /usr/include -idirafter /usr/include/x86_64-linux-gnu"
clang --target=aarch64-linux-android21 -mcpu=cortex-a53 -O3 -ffast-math -fPIC -fno-stack-protector -std=gnu11 -D_GNU_SOURCE -Wall -Wextra -Wno-unused-result -Wno-missing-field-initializers $inc -c "$here/nxui.c" -o "$out/nxui.o"
clang --target=aarch64-linux-android21 -c "$here/start.s" -o "$out/start.o"
ld.lld -pie -dynamic-linker /sbin/linker64 -z now --hash-style=both --allow-shlib-undefined -o "$out/nxui" "$out/start.o" "$out/nxui.o" -L"$out/lib" -l:libminuitwrp.so -l:libcrypto.so -l:libm.so -l:libc.so
# opens an install ZIP that was locked for one tablet
clang --target=aarch64-linux-android21 -mcpu=cortex-a53 -O2 -fPIC -fno-stack-protector -Wall $inc -c "$here/../../../tools/share/open/nxopen.c" -o "$out/nxopen.o"
ld.lld -pie -dynamic-linker /sbin/linker64 -z now --hash-style=both --allow-shlib-undefined -o "$out/nxopen" "$out/start.o" "$out/nxopen.o" -L"$out/lib" -l:libcrypto.so -l:libc.so
llvm-strip "$out/nxui" "$out/nxopen" 2>/dev/null || true
ls -l "$out/nxui" "$out/nxopen"

#!/usr/bin/env bash
# Build the benchmark binary that PocketLattice runs on the phone.
#
#   native/build.sh                # Android arm64 (static, runs from /data/local/tmp)
#   native/build.sh arm            # 32-bit Arm phones (armeabi-v7a)
#   native/build.sh x86_64         # x86-64 Android (emulators, some tablets) and Linux
#
# Needs: zig (https://ziglang.org/download/, used as a cross C compiler), curl, make, perl.
# It downloads OpenSSL from the official GitHub release, verifies nothing beyond TLS,
# builds static libssl and libcrypto and links pqbench against them. Takes a few minutes.
set -euo pipefail
OPENSSL_VERSION="${OPENSSL_VERSION:-4.1.1}"
ARCH="${1:-arm64}"
HERE="$(cd "$(dirname "$0")" && pwd)"
WORK="${WORK:-$HERE/.build}"
case "$ARCH" in
  arm64)  TARGET=aarch64-linux-musl; OSSL_TARGET=linux-aarch64; CPU=""; OUT="$HERE/../bin/pqbench-arm64" ;;
  arm)    TARGET=arm-linux-musleabihf; OSSL_TARGET=linux-armv4; CPU="-mcpu=generic+v7a"; OUT="$HERE/../bin/pqbench-arm" ;;
  x86_64) TARGET=x86_64-linux-musl;  OSSL_TARGET=linux-x86_64;  CPU=""; OUT="$HERE/../bin/pqbench-x86_64" ;;
  *) echo "unknown architecture: $ARCH (use arm64, arm or x86_64)"; exit 1 ;;
esac
command -v zig >/dev/null || { echo "zig not found on PATH"; exit 1; }
mkdir -p "$WORK" && cd "$WORK"
# OpenSSL records its install prefix inside the library. Configure a neutral one and link against
# the build tree, so that nothing about the machine that built the binary ends up in it.
SRC="$WORK/src-$ARCH"
if [ ! -f "$SRC/libcrypto.a" ] || [ ! -f "$SRC/libssl.a" ]; then
  [ -f openssl.tar.gz ] || curl -sL -o openssl.tar.gz "https://github.com/openssl/openssl/releases/download/openssl-$OPENSSL_VERSION/openssl-$OPENSSL_VERSION.tar.gz"
  rm -rf "$SRC" && mkdir "$SRC" && tar -xzf openssl.tar.gz -C "$SRC" --strip-components=1
  ( cd "$SRC" && ./Configure "$OSSL_TARGET" no-shared no-tests no-docs no-apps no-module --prefix=/opt/pocketlattice --openssldir=/opt/pocketlattice/ssl \
      CC="zig cc -target $TARGET $CPU" AR="zig ar" RANLIB="zig ranlib" >/dev/null \
    && make -j"$(nproc)" build_libs >/dev/null )
fi
zig cc -target "$TARGET" $CPU -static -O2 -s -I"$SRC/include" "$HERE/pqbench.c" "$SRC/libssl.a" "$SRC/libcrypto.a" -o "$OUT"
if grep -a -q -E "/home/|/Users/|$(id -un)@" "$OUT"; then echo "warning: the binary contains a path from this machine"; fi
ls -l "$OUT"
( cd "$(dirname "$OUT")" && sha256sum "$(basename "$OUT")" > "$(basename "$OUT").sha256" && cat "$(basename "$OUT").sha256" )

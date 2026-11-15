#!/bin/bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
BUILD="$ROOT/output/release-build/aria2"
VERSION=1.37.0
SHA256=60a420ad7085eb616cb6e2bdf0a7206d68ff3d37fb5a956dc44242eb2f79b66b
JOBS="${CLOUDMAIL_BUILD_JOBS:-8}"
[[ "$JOBS" =~ ^[1-9][0-9]*$ ]] || { echo 'CLOUDMAIL_BUILD_JOBS must be positive.' >&2; exit 2; }
mkdir -p "$BUILD"
ARCHIVE="$BUILD/aria2-$VERSION.tar.xz"
if [ ! -f "$ARCHIVE" ]; then
  curl --fail --location --silent --show-error "https://github.com/aria2/aria2/releases/download/release-$VERSION/aria2-$VERSION.tar.xz" -o "$ARCHIVE"
fi
echo "$SHA256  $ARCHIVE" | shasum -a 256 -c -
if [ ! -d "$BUILD/aria2-$VERSION" ]; then tar -xf "$ARCHIVE" -C "$BUILD"; fi
SDK="$(xcrun --sdk macosx --show-sdk-path)"
CC="$(xcrun -f clang)"
CXX="$(xcrun -f clang++)"
for ARCH in arm64 x86_64; do
  PROFILE="$BUILD/$ARCH"
  mkdir -p "$PROFILE"
  FLAGS="-arch $ARCH -isysroot $SDK -mmacosx-version-min=12.7 -O2 -g0 -ffile-prefix-map=$ROOT=. -ffile-prefix-map=$HOME=/build-home"
  SIGNATURE="$(printf '%s\n' "$FLAGS" "$CC" "$CXX" "$("$CC" --version)" | shasum -a 256 | cut -d ' ' -f 1)"
  if [ -f "$PROFILE/configuration.sha256" ] && [ "$(cat "$PROFILE/configuration.sha256")" != "$SIGNATURE" ]; then
    echo 'The compiler configuration changed. Use a fresh output/release-build/aria2 directory.' >&2
    exit 1
  fi
  (
    cd "$PROFILE"
    if [ ! -f Makefile ]; then
      env PATH=/usr/bin:/bin:/usr/sbin:/sbin \
        CC="$CC" CXX="$CXX" CFLAGS="$FLAGS" CXXFLAGS="$FLAGS -std=c++11" \
        LDFLAGS="-arch $ARCH -isysroot $SDK -mmacosx-version-min=12.7" \
        LIBXML2_CFLAGS="-I$SDK/usr/include/libxml2" LIBXML2_LIBS="-lxml2" \
        PKG_CONFIG=/usr/bin/false \
        "$BUILD/aria2-$VERSION/configure" --host="$ARCH-apple-darwin" \
        --disable-dependency-tracking --disable-nls --disable-bittorrent \
        --without-openssl --without-gnutls --without-libnettle --without-libgcrypt \
        --without-libssh2 --without-libcares --without-sqlite3 \
        > configure-output.log 2>&1 || { tail -60 configure-output.log; exit 1; }
      printf '%s\n' "$SIGNATURE" > configuration.sha256
    fi
    /usr/bin/make -j"$JOBS" > build-output.log 2>&1 || { tail -80 build-output.log; exit 1; }
  )
done
xcrun lipo -create "$BUILD/arm64/src/aria2c" "$BUILD/x86_64/src/aria2c" -output "$BUILD/aria2c"
codesign --force --sign - "$BUILD/aria2c"
if otool -L "$BUILD/aria2c" | /usr/bin/grep -E '^[[:space:]]+/(opt/|usr/local/|Users/)'; then
  echo 'Unexpected external runtime dependency.' >&2
  exit 1
fi
"$BUILD/aria2c" --version

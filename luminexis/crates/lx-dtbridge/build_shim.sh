#!/usr/bin/env bash
# Build dtbridge.dll with MSYS2 UCRT64 against the read-only S4 install.
# Headers are read from the S4 source and build trees (they are not in the
# install prefix). This script does not write into spikes/s4_dt_build.
set -eu
cd "$(dirname "$0")"
if [ "${MSYSTEM:-}" != "UCRT64" ]; then
  echo "build_shim.sh requires an MSYS2 UCRT64 shell (MSYSTEM=${MSYSTEM:-unset})" >&2
  exit 1
fi
case "$(command -v gcc)" in
  *ucrt64*) ;;
  *) echo "gcc is not the UCRT64 compiler: $(command -v gcc)" >&2; exit 1 ;;
esac

INSTALL=/c/Dev/LUMINEXIS/spikes/s4_dt_build/install
SRC=/c/Dev/LUMINEXIS/spikes/s4_dt_build/src/src
BUILD=/c/Dev/LUMINEXIS/spikes/s4_dt_build/build/bin
if [ ! -f "$INSTALL/bin/libdarktable.dll" ]; then
  echo "missing $INSTALL/bin/libdarktable.dll" >&2
  exit 1
fi
if [ ! -f "$SRC/common/darktable.h" ]; then
  echo "missing $SRC/common/darktable.h" >&2
  exit 1
fi

INC="-I$BUILD -I$SRC -I$SRC/external/LuaAutoC -I$SRC/external/whereami/src -isystem $SRC/external -isystem $SRC/external/OpenCL -Ic"
INC="$INC $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw 2>/dev/null || true)"
INC="$INC -isystem /ucrt64/include/GraphicsMagick"
mkdir -p build
echo "gcc: $(gcc --version | head -1)"
echo "link: $INSTALL/bin/libdarktable.dll"
g++ -std=c++17 -O2 -c $(pkg-config --cflags exiv2) c/export_exif.cc -o build/export_exif.o
# -DDTB_BUILD matches the header; c/dtbridge.c also defines it before the include.
gcc -DHAVE_CONFIG_H -DHAVE_OPENCL -DUSE_LUA -D_USE_MATH_DEFINES -D__USE_MINGW_ANSI_STDIO=1 \
  -DGDK_DISABLE_DEPRECATED -std=gnu99 -O2 -shared -fopenmp \
  $INC c/dtbridge.c build/export_exif.o -o build/dtbridge.dll \
  "$INSTALL/bin/libdarktable.dll" $(pkg-config --libs glib-2.0 gobject-2.0 gmodule-2.0 exiv2) -lstdc++
ls -l build/dtbridge.dll
echo "exports:"
objdump -x build/dtbridge.dll | grep -E "dtb_" || true

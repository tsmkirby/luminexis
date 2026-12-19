#!/usr/bin/env bash
# P4-48: build the tap cross-check binary. It loads bin/p448_taps.dll (the shipped
# common/*.c compiled by this toolchain) AND libdarktable.dll (the shipped Rev4
# build) and compares their results lane by lane.
set -eu
export PATH="/ucrt64/bin:/usr/bin:$PATH"
cd /c/Dev/LUMINEXIS/tools/module_oracle
B=/c/Dev/LUMINEXIS/spikes/s4_dt_build
S=$B/src/src
INC="-I$B/build/bin -I$S -I$S/external/LuaAutoC -I$S/external/whereami/src -I$S/external/LibRaw -isystem $S/external -isystem $S/external/OpenCL"
INC="$INC $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw 2>/dev/null || true)"
INC="$INC -isystem /ucrt64/include/GraphicsMagick"
gcc -DHAVE_CONFIG_H -D_USE_MATH_DEFINES -D__USE_MINGW_ANSI_STDIO=1 -std=c99 -O2 \
  $INC c/p448_xcheck.c -o bin/p448_xcheck.exe
ls -l bin/p448_xcheck.exe

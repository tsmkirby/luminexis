#!/usr/bin/env bash
# P4-48: stage-tap oracle for shadhi / bilat / atrous.
#
# Two objects, deliberately separate:
#   c/p448_tap_shipped.c  calls only SHIPPED libdarktable entry points, so every number
#                         it returns is the object darktable itself runs;
#   c/p448_tap_replica.c  the three stages darktable does not expose (bilateral line
#                         passes, the EAW 25-tap body, shadhi's mixing loop),
#                         transcribed and proved against the shipped output by
#                         bin/p448_xcheck.exe before any fixture uses them.
#
# Flags are the s4 build's own for these units (build/compile_commands.json):
# -O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations -mtune=generic.
set -eu
export PATH="/ucrt64/bin:/usr/bin:$PATH"
cd /c/Dev/LUMINEXIS/tools/module_oracle
B=/c/Dev/LUMINEXIS/spikes/s4_dt_build
S=$B/src/src
INC="-I$B/build/bin -I$S -I$S/external/LuaAutoC -I$S/external/whereami/src -I$S/external/LibRaw -isystem $S/external -isystem $S/external/OpenCL"
INC="$INC $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw 2>/dev/null || true)"
INC="$INC -isystem /ucrt64/include/GraphicsMagick"
DEF="-DHAVE_CONFIG_H -DHAVE_OPENCL -DUSE_LUA -D_USE_MATH_DEFINES -D__USE_MINGW_ANSI_STDIO=1 \
  -DGDK_DISABLE_DEPRECATED -DSQLITE_CORE -DHAVE_LIBRAW=1 -DHAVE_IMATH -DHAVE_ISO_CODES \
  -DHAVE_BUILTIN_CPU_SUPPORTS"
FL="-O3 -DNDEBUG -ffast-math -fno-finite-math-only -fexpensive-optimizations -mtune=generic \
  -std=c99 -fopenmp"

mkdir -p work/p448obj
for u in shipped replica; do
  gcc $DEF $FL $INC -c "c/p448_tap_$u.c" -o "work/p448obj/$u.o"
done
gcc -shared -fopenmp -o bin/p448_taps.dll work/p448obj/shipped.o work/p448obj/replica.o \
  -L$B/build/bin -ldarktable -llcms2 \
  $(pkg-config --libs glib-2.0 gobject-2.0 gmodule-2.0 2>/dev/null || true)
ls -l bin/p448_taps.dll

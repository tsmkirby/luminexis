#!/usr/bin/env bash
# P4-48: stage-tap oracle for shadhi / bilat / atrous.
#
# The tap TU compiles the *shipped* common/ helper sources into one object with the
# same code-generation flags the s4 build used for those units (`-O3 -ffast-math
# -fno-finite-math-only`, build/compile_commands.json), so the taps are the object
# darktable runs, not a re-derivation of it.  The module TU (iop/*.c) cannot be
# included — its static helpers link against GUI/pipe state — so the module-level
# arithmetic is driven through the module's own process() via dtbridge, and the
# stage taps come from the shared helpers below plus the copies of the two
# file-static stages the dossier names (shadhi's coefficient/mix body and atrous's
# get_scales, both reproduced verbatim in p448_taps.c and cross-checked against the
# process() output that darktable produces).
set -eu
export PATH="/ucrt64/bin:/usr/bin:$PATH"
cd /c/Dev/LUMINEXIS/tools/module_oracle
B=/c/Dev/LUMINEXIS/spikes/s4_dt_build
S=$B/src/src
INC="-I$B/build/bin -I$S -I$S/external/LuaAutoC -I$S/external/whereami/src -I$S/external/LibRaw -isystem $S/external -isystem $S/external/OpenCL"
INC="$INC $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw 2>/dev/null || true)"
INC="$INC -isystem /ucrt64/include/GraphicsMagick"
gcc -DHAVE_CONFIG_H -DHAVE_OPENCL -DUSE_LUA -D_USE_MATH_DEFINES -D__USE_MINGW_ANSI_STDIO=1 \
  -DGDK_DISABLE_DEPRECATED -DSQLITE_CORE -DHAVE_LIBRAW=1 -DHAVE_IMATH -DHAVE_ISO_CODES \
  -O3 -ffast-math -fno-finite-math-only -fexpensive-optimizations \
  -std=c99 -shared -fopenmp \
  $INC c/p448_taps.c -o bin/p448_taps.dll \
  -L$B/build/bin -ldarktable -llcms2 \
  $(pkg-config --libs glib-2.0 gobject-2.0 gmodule-2.0 2>/dev/null || true)
ls -l bin/p448_taps.dll

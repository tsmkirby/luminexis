cd /c/Dev/LUMINEXIS/spikes/s4_dt_build/stub
B=/c/Dev/LUMINEXIS/spikes/s4_dt_build; S=$B/src/src
INC="-I$B/build/bin -I$S -I$S/external/LuaAutoC -I$S/external/whereami/src -isystem $S/external -isystem $S/external/OpenCL"
INC="$INC $(pkg-config --cflags gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw 2>/dev/null) -isystem /ucrt64/include/GraphicsMagick"
cc -DHAVE_CONFIG_H -DHAVE_OPENCL -DUSE_LUA -D_USE_MATH_DEFINES -D__USE_MINGW_ANSI_STDIO=1 -DGDK_DISABLE_DEPRECATED -std=gnu99 -O2 -fopenmp $INC dt_stub.c -o dt_stub.exe -L$B/build/bin -ldarktable $(pkg-config --libs glib-2.0 gobject-2.0 gmodule-2.0) 2>&1 | head -30
ls -l dt_stub.exe

#!/bin/bash
# official darktable Windows MSYS2 UCRT64 steps (packaging/windows/README.md)
S=$(date +%s); t(){ echo "== $1 at +$(( $(date +%s)-S ))s"; }
t pacman-Syu-1; pacman -Syu --noconfirm
t pacman-Syu-2; pacman -Syu --noconfirm
t base; pacman -S --needed --noconfirm base-devel git intltool po4a
pacman -S --needed --noconfirm mingw-w64-ucrt-x86_64-{cc,cmake,gcc-libs,ninja,omp}
t deps; pacman -S --needed --noconfirm mingw-w64-ucrt-x86_64-{libxslt,python-jsonschema,curl,drmingw,exiv2,gettext,gmic,graphicsmagick,gtk3,icu,imath,iso-codes,lcms2,lensfun,libavif,libarchive,libgphoto2,libheif,libjpeg-turbo,libjxl,libpng,libraw,librsvg,libsecret,libtiff,libwebp,libxml2,lua54,openexr,openjpeg2,osm-gps-map,portmidi,potrace,pugixml,SDL2,sqlite3,webp-pixbuf-loader,zlib}
t submodules; cd /c/Dev/LUMINEXIS/spikes/s4_dt_build/src && git submodule update --init --recursive --depth 1
t configure; cmake -G Ninja -DCMAKE_BUILD_TYPE=Release -DCMAKE_INSTALL_PREFIX=/c/Dev/LUMINEXIS/spikes/s4_dt_build/install -DBINARY_PACKAGE_BUILD=ON -S . -B ../build
t build; cmake --build ../build
t install; cmake --install ../build
t done

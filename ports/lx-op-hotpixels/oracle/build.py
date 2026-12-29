"""Build the Windows-only test driver. Pass the s4_dt_build directory."""
import os
from pathlib import Path
import subprocess
import sys
import tempfile

root = Path(sys.argv[1]).resolve()
src = root / 'src/src'
target = Path(os.environ['CARGO_TARGET_DIR'])
target.mkdir(parents=True, exist_ok=True)
ucrt = Path(sys.executable).parent
headers = [root/'build/bin', src, src/'external/LuaAutoC', src/'external/whereami/src',
           src/'external/OpenCL', src/'external', ucrt.parent/'include/GraphicsMagick']
packages = """gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0
libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl libjpeg libtiff-4 exiv2 libraw"""
env = dict(os.environ, PATH=str(ucrt)+os.pathsep+os.environ['PATH'])
flags = subprocess.check_output([ucrt/'pkg-config.exe', '--cflags', *packages.split()],
                                env=env, text=True).split()
with tempfile.TemporaryDirectory(dir=target) as tmp:
    subprocess.run([ucrt/'gcc.exe', '-DHAVE_CONFIG_H', '-DHAVE_OPENCL', '-DUSE_LUA',
                    '-D_USE_MATH_DEFINES', '-D__USE_MINGW_ANSI_STDIO=1', '-std=gnu99',
                    '-O2', '-fopenmp', *[f'-I{p.as_posix()}' for p in headers], *flags,
                    Path(__file__).with_name('driver.c'), root/'install/bin/libdarktable.dll',
                    '-lgmodule-2.0', '-lglib-2.0', '-lintl', '-o', target/'hotpixels-oracle.exe'],
                   env=dict(env, TMP=tmp, TEMP=tmp, TMPDIR=tmp), check=True, timeout=180)

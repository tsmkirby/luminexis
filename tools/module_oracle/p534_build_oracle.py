"""Build the P5-34 oracle adapter without modifying the shipped runtime."""
import argparse
import os
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument("main", type=Path, help="workspace with the pinned s4 install")
parser.add_argument("output", type=Path, help="ignored output directory")
args = parser.parse_args()
build = args.main.resolve() / "spikes/s4_dt_build"
source = build / "src/src"
output = args.output.resolve()
output.mkdir(parents=True, exist_ok=True)
temp = output / "gcc-tmp"
temp.mkdir(exist_ok=True)
mingw = Path("C:/msys64/ucrt64")
env = dict(os.environ, PATH=f"{mingw / 'bin'}{os.pathsep}{os.environ['PATH']}",
           TMP=str(temp), TEMP=str(temp), TMPDIR=str(temp))
pkg = mingw / "bin/pkg-config.exe"
flags = subprocess.check_output([str(pkg), "--cflags", *(
    "gtk+-3.0 librsvg-2.0 json-glib-1.0 lua5.4 libsoup-3.0 lensfun libxml-2.0 "
    "libsecret-1 osmgpsmap-1.0 Imath OpenEXR sqlite3 lcms2 libpng libcurl "
    "libjpeg libtiff-4 exiv2 libraw"
).split()], env=env, text=True).split()
libs = subprocess.check_output(
    [str(pkg), "--libs", "glib-2.0", "gobject-2.0", "gmodule-2.0"], env=env, text=True,
).split()
harness = Path(__file__).resolve().parent / "c"
shim = (harness / "dtbridge.c").read_text(encoding="utf-8")
anchor = "  pipe->iwidth = cfg->buf_w;"
assert shim.count(anchor) == 1
# p434 originally set piece->iscale only. Haze removal reads pipe->iscale.
shim = shim.replace(anchor, "  pipe->iscale = cfg->iscale > 0.0f ? cfg->iscale : 1.0f;\n" + anchor)
adapted = output / "p534_oracle.c"
adapted.write_text(shim, encoding="utf-8")
subprocess.run([
    str(mingw / "bin/gcc.exe"), "-DHAVE_CONFIG_H", "-DHAVE_OPENCL", "-DUSE_LUA",
    "-D_USE_MATH_DEFINES", "-D__USE_MINGW_ANSI_STDIO=1", "-DGDK_DISABLE_DEPRECATED",
    "-DBTB_BUILD", "-std=gnu99", "-O2", "-shared", "-fopenmp",
    f"-I{build / 'build/bin'}", f"-I{source}", f"-I{source / 'external/LuaAutoC'}",
    f"-I{source / 'external/whereami/src'}", f"-I{source / 'external/LibRaw'}",
    "-isystem", str(source / "external"), "-isystem", str(source / "external/OpenCL"),
    "-isystem", str(mingw / "include/GraphicsMagick"), f"-I{harness}",
    *flags, str(adapted), "-o", str(output / "p534_oracle.dll"),
    f"-L{build / 'build/bin'}", f"-L{mingw / 'lib'}", "-ldarktable", "-llcms2",
    "-lsqlite3", *libs,
], env=env, check=True)

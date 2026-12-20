"""Build the harness against the original shipped objects, without rebuilding them."""
import os
import pathlib
import subprocess
import json
import hashlib

HERE = pathlib.Path(__file__).resolve().parent
BUILD = pathlib.Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/build")
BIN = pathlib.Path("C:/msys64/ucrt64/bin")
TARGET = HERE.parent / "target" / "oracle"
TARGET.mkdir(parents=True, exist_ok=True)
ENV = dict(os.environ, PATH=str(BIN)+";"+str(BUILD/"bin")+";"+os.environ["PATH"])
entries = json.loads((BUILD/"compile_commands.json").read_text())
entry = next(e for e in entries if e["file"].endswith("/introspection_bilat.c"))
args = entry["command"].split()
args = args[:args.index("-include")]
args += ["-o", str(TARGET/"oracle.obj"), "-c", str(HERE/"oracle.c")]
objects = [BUILD/"lib/darktable/plugins/CMakeFiles/bilat.dir/introspection_bilat.c.obj",
           BUILD/"bin/CMakeFiles/lib_darktable.dir/common/locallaplacian.c.obj",
           BUILD/"bin/CMakeFiles/lib_darktable.dir/common/bilateral.c.obj"]
def hashes():
    return {str(p): hashlib.sha256(p.read_bytes()).hexdigest() for p in objects}
before = hashes()
try:
    subprocess.run(args, cwd=TARGET, env=ENV, check=True, timeout=600)
    subprocess.run([str(BIN/"gcc.exe"), "-fopenmp", "-Wl,--allow-multiple-definition", "-o", str(TARGET/"oracle.exe"),
                    str(TARGET/"oracle.obj"), *map(str,objects),
                    str(BUILD/"bin/libdarktable.dll.a"), "-lgtk-3", "-lgobject-2.0",
                    "-lglib-2.0", "-lintl"], cwd=TARGET, env=ENV, check=True, timeout=600)
finally:
    assert hashes() == before
    print("Shipped object hashes unchanged:", before)


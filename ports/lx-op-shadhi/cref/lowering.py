"""Dump GCC optimized GIMPLE for lowering analysis, using shipped flags."""
import json
import os
from pathlib import Path
import subprocess
import hashlib

crate = Path(__file__).resolve().parents[1]
build = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/build")
out = crate / "target/cref"
out.mkdir(parents=True, exist_ok=True)
bin_dir = Path("C:/msys64/ucrt64/bin")
env = dict(os.environ, PATH=str(bin_dir) + os.pathsep + os.environ["PATH"])
entries = json.loads((build / "compile_commands.json").read_text())
for name in ("gaussian", "bilateral", "introspection_shadhi"):
    entry = next(e for e in entries if e["file"].endswith("/" + name + ".c"))
    args = entry["command"].split()
    obj = out / (name + ".obj")
    args[args.index("-o") + 1] = str(obj)
    subprocess.run(args + ["-fdump-tree-optimized=" + str(out / (name + ".gimple"))],
                   cwd=out, env=env, check=True)
    for tag, src in [("shipped", entry["output"]), ("rebuild", obj)]:
        dest = out / (name + "." + tag + ".text")
        subprocess.run([str(bin_dir / "objcopy.exe"), "-O", "binary", "-j", ".text",
                        str(src), str(dest)], cwd=out, env=env, check=True)
        print(name, tag, hashlib.sha256(dest.read_bytes()).hexdigest())
    assert (out / (name + ".shipped.text")).read_bytes() == (out / (name + ".rebuild.text")).read_bytes()

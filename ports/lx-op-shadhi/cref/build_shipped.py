"""Link the three unchanged shipped objects. All generated files live in target."""
import json
import os
from pathlib import Path
import subprocess

crate = Path(__file__).resolve().parents[1]
build = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/build")
bin_dir = Path("C:/msys64/ucrt64/bin")
out = crate / "target" / "cref"
out.mkdir(parents=True, exist_ok=True)
env = dict(os.environ, PATH=str(bin_dir) + os.pathsep + os.environ["PATH"], OMP_NUM_THREADS="1")
entries = json.loads((build / "compile_commands.json").read_text())
entry = next(e for e in entries if e["file"].endswith("/introspection_shadhi.c"))
objects = [Path(entry["output"])] + [
    build / "bin/CMakeFiles/lib_darktable.dir/common" / (name + ".c.obj")
    for name in ("gaussian", "bilateral")
]

def run(args, **kwargs):
    return subprocess.run([str(a) for a in args], cwd=out, env=env, check=True, **kwargs)

def symbols(option, obj):
    return {line.split()[-1] for line in run([bin_dir / "nm.exe", option, obj],
            capture_output=True, text=True).stdout.splitlines() if line.strip()}

undefined = set.union(*(symbols("-u", obj) for obj in objects))
defined = set.union(*(symbols("--defined-only", obj) for obj in objects))
real = {"dt_alloc_aligned", "dt_free_align", "dt_print_ext", "darktable",
        "dt_iop_have_required_input_format"}
unused = sorted(name for name in undefined - defined - real
                if name.startswith(("dt_", "gtk_", "__imp_g_", "libintl_")))
stubs = ["#include <stdlib.h>", "#include <stdio.h>"]
for name in unused:
    if name.startswith("__imp_"):
        stubs.append(f'static void fail_{name}(void) {{ abort(); }}')
        stubs.append(f'void *{name} = fail_{name};')
    else:
        stubs.append(f'void {name}(void) {{ fprintf(stderr, "unexpected {name}\\n"); abort(); }}')
(out / "stubs.c").write_text("\n".join(stubs) + "\n")
args = entry["command"].split()
flags = args[1:args.index("-include")]
flags = [f for f in flags if f not in ("-Werror", "-Wfatal-errors")]
run([bin_dir / "gcc.exe", *flags, crate / "cref/driver.c", out / "stubs.c",
     *objects, "-o", out / "shipped.exe"])
print(out / "shipped.exe")

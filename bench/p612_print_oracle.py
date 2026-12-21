"""Build the excluded Windows print objects using the pinned darktable build's C flags."""

import argparse
import json
import os
from pathlib import Path
import shlex
import subprocess


def main():
    repo = Path(__file__).resolve().parents[1]
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("reference", type=Path, help="darktable spikes/s4_dt_build directory")
    args = parser.parse_args()
    reference = args.reference.resolve()
    build = reference / "build"
    entries = json.loads((build / "compile_commands.json").read_text(encoding="utf-8"))
    command = next(entry["command"] for entry in entries if entry["file"].endswith("/common/pdf.c"))
    flags = shlex.split(command, posix=False)
    flags = flags[:flags.index("-o")]
    out = repo / "target" / "p612"
    temp = out / "gcc-tmp"
    temp.mkdir(parents=True, exist_ok=True)
    compiler_dir = str(Path(flags[0]).parent)
    env = dict(os.environ, TMP=str(temp), TEMP=str(temp), TMPDIR=str(temp),
               PATH=compiler_dir + os.pathsep + os.environ["PATH"])
    objects = []
    for source in (reference / "src/src/common/printprof.c", reference / "src/src/common/printing.c",
                   repo / "bench/p612_print_oracle.c"):
        dest = out / (source.stem + ".obj")
        warning = ["-Wno-error=maybe-uninitialized"] if source.name == "printing.c" else []
        subprocess.run([*flags, *warning, "-o", str(dest), "-c", str(source)],
                       env=env, check=True, timeout=600)
        objects.append(str(dest))
    exe = out / "print-oracle.exe"
    subprocess.run([flags[0], "-fopenmp", *objects,
                    str(build / "bin/libdarktable.dll.a"), "-llcms2", "-o", str(exe)],
                   env=env, check=True, timeout=600)
    print(exe)


if __name__ == "__main__":
    main()

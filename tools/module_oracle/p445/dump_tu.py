"""P4-45: re-run one s4 TU with extra GCC dump flags.

usage: dump_tu.py <source suffix> <extra flags...>

Reads the s4 build's own compile_commands.json entry for that source and rewrites
only the output object and the appended flags, so the lowering dumped is the
shipped one.
"""
import json
import os
import subprocess
import sys

CC = r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\build\compile_commands.json"
OUT = r"C:\Dev\LUMINEXIS\tools\module_oracle\work"


def main() -> int:
    want = sys.argv[1]
    extra = sys.argv[2:]
    entries = json.load(open(CC, encoding="utf-8"))
    for e in entries:
        f = e["file"].replace("\\", "/")
        if not f.endswith(want):
            continue
        argv = e["command"].split()
        # `-c <source>` is the last pair; `-o <obj>` sits just before it
        assert argv[-2] == "-c", argv[-4:]
        src = argv[-1]
        argv = argv[:-2]
        if "-o" in argv:
            i = argv.index("-o")
            del argv[i : i + 2]
        obj = os.path.join(OUT, "p445_" + os.path.basename(src.replace("\\", "/")) + ".o")
        # every include path in the s4 command is absolute, so the dump can run from
        # this tool's own work directory and leave no generated text in the build tree
        cmd = argv + ["-c", src, "-o", obj, "-dumpbase", "p445"] + extra
        print(f"dumping {src} in {OUT} with the build's own flags plus {' '.join(extra)}")
        return subprocess.run(cmd, cwd=OUT).returncode
    print(f"no compile_commands entry for {want}")
    return 2


if __name__ == "__main__":
    raise SystemExit(main())

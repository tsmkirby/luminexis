"""Dump the optimized Bayer workers and verify their code against the shipped objects."""
import hashlib
import os
from pathlib import Path
import re
import shlex
import subprocess


def main():
    root = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build")
    build = root / "build"
    work = Path(__file__).resolve().parents[1] / "target" / "bayer-lowering"
    temp = work / "gcc-tmp"
    temp.mkdir(parents=True, exist_ok=True)
    bin_dir = Path("C:/msys64/ucrt64/bin")
    env = dict(os.environ, PATH=f"{bin_dir};{os.environ['PATH']}",
               TMP=str(temp), TEMP=str(temp), TMPDIR=str(temp))
    ninja = (build / "build.ninja").read_text(encoding="utf-8")

    for compiler, source in (
        ("g++", root / "src/src/iop/demosaicing/amaze.cc"),
        ("gcc", build / "lib/darktable/plugins/introspection_demosaic.c"),
    ):
        rule = re.search(
            rf"^build ([^:]+/{re.escape(source.name)}\.obj):[^\n]+\n((?:  [^\n]+\n)+)",
            ninja, re.M)
        if rule is None:
            raise RuntimeError(f"Missing CMake rule for {source}")
        shipped = build / rule[1]
        flags = dict(re.findall(r"^  (DEFINES|INCLUDES|FLAGS) = (.+)$", rule[2], re.M))
        args = [arg for key in ("DEFINES", "INCLUDES", "FLAGS") for arg in shlex.split(flags[key])]
        dump = work / f"{source.stem}.optimized"
        rebuilt = work / f"{source.name}.obj"
        subprocess.run([bin_dir / f"{compiler}.exe", *args, f"-fdump-tree-optimized={dump}",
                        "-o", rebuilt, "-c", source], env=env, check=True, timeout=180)

        for section in (".text", ".rdata"):
            sections = []
            for label, obj in (("shipped", shipped), ("rebuilt", rebuilt)):
                raw = work / f"{source.stem}.{label}{section}"
                subprocess.run([bin_dir / "objcopy.exe", "-O", "binary", "-j", section, obj, raw],
                               check=True, timeout=30)
                sections.append(raw.read_bytes())
            assert sections[0] == sections[1], (source.name, section)
            print(f"{source.name} {section}: {len(sections[0])} bytes match, "
                  f"SHA-256 {hashlib.sha256(sections[0]).hexdigest()}", flush=True)
        with (work / f"{source.stem}.disasm").open("wb") as listing:
            subprocess.run([bin_dir / "objdump.exe", "-drwC", "-Mintel", shipped],
                           stdout=listing, check=True, timeout=30)


if __name__ == "__main__":
    main()

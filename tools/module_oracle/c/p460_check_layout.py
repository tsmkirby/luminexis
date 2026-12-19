"""Compile ABI assertions after each generated s4 module translation unit."""
import json
import shlex
import subprocess
from pathlib import Path

here = Path(__file__).resolve().parent
build = here.parents[2] / "spikes" / "s4_dt_build" / "build"
commands = json.loads((build / "compile_commands.json").read_text())
for module, definition in [("colorbalancergb", "CB"), ("rgbcurve", "RGB")]:
    entry, = (item for item in commands
              if Path(item["file"]).name == f"introspection_{module}.c")
    command = shlex.split(entry["command"], posix=False)
    flags = command[:command.index("-o")]
    source = f'#include "{Path(entry["file"]).as_posix()}"\n'
    source += f'#include "{(here / "p460_layout_check.c").as_posix()}"\n'
    subprocess.run([*flags, f"-DP460_CHECK_{definition}", "-fsyntax-only", "-x", "c", "-"],
                   input=source, text=True, cwd=entry["directory"], check=True)
    print(f"{module} piece layout verified")

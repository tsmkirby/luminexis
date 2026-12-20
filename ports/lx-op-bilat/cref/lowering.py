"""Recover GCC lowering for the two shipped CPU kernels, in the local target."""
from pathlib import Path
import hashlib
import json
import subprocess
import os

HERE = Path(__file__).resolve().parent
BUILD = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/build")
BIN = Path("C:/msys64/ucrt64/bin")
TARGET = HERE.parent/"target"/"oracle"
TARGET.mkdir(parents=True,exist_ok=True)
ENV = dict(os.environ, PATH=str(BIN)+";"+os.environ["PATH"])
entries = json.loads((BUILD/"compile_commands.json").read_text())
for name in ("locallaplacian","bilateral"):
    entry = next(e for e in entries if e["file"].endswith("/common/"+name+".c"))
    shipped = BUILD / entry["output"]
    before = hashlib.sha256(shipped.read_bytes()).hexdigest()
    args = entry["command"].split()
    obj = TARGET/(name+".obj")
    args[args.index("-o")+1] = str(obj)
    subprocess.run(args+["-fdump-tree-optimized="+str(TARGET/(name+".gimple"))],
                   cwd=TARGET,env=ENV,check=True,timeout=600)
    for path,label in ((shipped,"shipped"),(obj,"rebuilt")):
        dest = TARGET/(name+"."+label+".text")
        subprocess.run([str(BIN/"objcopy.exe"),"-O","binary","-j",".text",str(path),str(dest)],
                       cwd=TARGET,env=ENV,check=True,timeout=600)
    with (TARGET/(name+".asm")).open("w") as out:
        subprocess.run([str(BIN/"objdump.exe"),"-drwC","-Mintel",str(shipped)],
                       cwd=TARGET,env=ENV,stdout=out,check=True,timeout=600)
    assert hashlib.sha256(shipped.read_bytes()).hexdigest()==before
    equal = (TARGET/(name+".shipped.text")).read_bytes()==(TARGET/(name+".rebuilt.text")).read_bytes()
    print(name,".text equal:",equal)
    assert equal

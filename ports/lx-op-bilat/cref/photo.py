"""Capture a genuine Leica crop using LibRaw's linear sRGB demosaic, then Lab D50.

The crop is a common input for both operators, independent of darktable's
upstream color pipeline. The RAW is read only; all outputs stay under target.
"""
from pathlib import Path
import hashlib
import struct
import subprocess
import os

HERE = Path(__file__).resolve().parent
ROOT = HERE.parents[2]
TARGET = HERE.parent/"target"/"oracle"
RAW = ROOT/"bench/work/corpus/leica.dng"
BIN = Path("C:/msys64/ucrt64/bin")
BUILD = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/build")
ENV = dict(os.environ, PATH=str(BIN)+";"+str(BUILD/"bin")+";"+os.environ["PATH"])
before = hashlib.sha256(RAW.read_bytes()).hexdigest()
try:
    result = subprocess.run([str(BIN/"dcraw_emu.exe"),"-w","-4","-o","1","-t","0",
                             "-B","1000","1000","129","97","-Z","-",str(RAW)],
                            cwd=TARGET,env=ENV,capture_output=True,check=True,timeout=600)
    magic,dims,maxval,data = result.stdout.split(b"\n",3)
    assert magic==b"P6" and maxval==b"65535", (magic,dims,maxval,result.stderr)
    w,h=map(int,dims.split())
    assert len(data)==w*h*6
    def f(v):
        return v**(1/3) if v>(6/29)**3 else v/(3*(6/29)**2)+4/29
    lab=[]
    for r,g,b in struct.iter_unpack(">HHH",data):
        r,g,b=r/65535,g/65535,b/65535
        x=f((.4360747*r+.3850649*g+.1430804*b)/.96422)
        y=f(.2225045*r+.7168786*g+.0606169*b)
        z=f((.0139322*r+.0971045*g+.7141733*b)/.82521)
        lab.extend((116*y-16,500*(x-y),200*(y-z),1))
    manifest_path=TARGET/"cases.txt"
    cases=[line for line in manifest_path.read_text().splitlines() if "-leica " not in line]
    for mode in (1,0):
        name=f"{mode}-{w}x{h}-leica"
        inp=TARGET/(name+".in.f32")
        inp.write_bytes(struct.pack("<"+"f"*len(lab),*lab))
        r,s=(.5,.5) if mode else (20,50)
        args=[w,h,mode,r,s,.25,.5,1,1]
        out=subprocess.run([str(TARGET/"oracle.exe"),*map(str,args),str(inp)],
                           cwd=TARGET,env=ENV,capture_output=True,check=True,timeout=600)
        assert len(out.stdout)==len(lab)*4
        (TARGET/(name+".out.f32")).write_bytes(out.stdout)
        cases.append(name+" "+" ".join(map(str,args)))
        print(name,flush=True)
    manifest_path.write_text("\n".join(cases)+"\n")
finally:
    assert hashlib.sha256(RAW.read_bytes()).hexdigest()==before
    print("RAW SHA-256 unchanged:",before)


"""Generate deterministic synthetic Labx inputs and shipped process captures."""
from pathlib import Path
import os
import random
import struct
import subprocess

HERE = Path(__file__).resolve().parent
TARGET = HERE.parent / "target" / "oracle"
BUILD = Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/build")
ENV = dict(os.environ, PATH=r"C:\msys64\ucrt64\bin;"+str(BUILD/"bin")+";"+os.environ["PATH"])
rng = random.Random(76)
cases = []
for mode in (1, 0):
    for w,h,kind in [(4,4,"flat"),(17,19,"gradient"),(32,16,"edge"),(31,33,"noise"),(9,7,"extremes"),(65,48,"gradient")]:
        for variant in (0,1):
            r,s,detail,mid = ((0.5,0.5,0.25,0.5) if mode else (20,50,0.25,0.5))
            if variant:
                r,s,detail,mid = ((1.8,0.1,-0.75,0.15) if mode else (5,3,2,0.5))
            scale = 0.25 if variant else 1
            name = f"{mode}-{w}x{h}-{kind}-{variant}"
            values = []
            for j in range(h):
                for i in range(w):
                    L = {"flat": 50, "gradient": 100*(i+j)/(w+h-2),
                         "edge": 12 if i<w//2 else 88,
                         "noise": rng.uniform(0,100),
                         "extremes": [-50,0,1,100,180][(i+j)%5]}[kind]
                    values.extend((L, i*0.5-10, j*0.25, 0.75))
            inp = TARGET/(name+".in.f32")
            inp.write_bytes(struct.pack("<"+"f"*len(values),*values))
            args = [w,h,mode,r,s,detail,mid,1,scale]
            result = subprocess.run([str(TARGET/"oracle.exe"),*map(str,args),str(inp)],
                                    env=ENV,cwd=TARGET,capture_output=True,check=True,timeout=600)
            assert len(result.stdout)==len(values)*4, (name,len(result.stdout),result.stderr)
            (TARGET/(name+".out.f32")).write_bytes(result.stdout)
            cases.append(name+" "+" ".join(map(str,args)))
            print(name,flush=True)
for w,h in ((1,1),(1,9),(9,1)):
    name=f"1-{w}x{h}-tiny"
    inp=TARGET/(name+".in.f32")
    inp.write_bytes(struct.pack("<"+"f"*(4*w*h), *([50.0,0.0,0.0,1.0]*w*h)))
    args=[w,h,1,.5,.5,.25,.5,1,1]
    out=subprocess.run([str(TARGET/"oracle.exe"),*map(str,args),str(inp)],
                       env=ENV,cwd=TARGET,capture_output=True,check=True,timeout=600)
    assert len(out.stdout)==w*h*16
    (TARGET/(name+".out.f32")).write_bytes(out.stdout)
    cases.append(name+" "+" ".join(map(str,args)))
for mode,r,s,detail,mid,iscale,scale,label in [
    (1,0,2,4,.001,1,2,"midtone-min"),
    (1,2,0,-1,1,2,.5,"midtone-max"),
    (0,0,2,.25,.5,1,1,"range-zero"),
    (0,1,0,-1,.5,1,2,"spatial-zero"),
    (0,100,100,4,.5,2,.5,"range-max"),
]:
    w,h=19,21
    name=f"{mode}-{label}"
    inp=TARGET/(name+".in.f32")
    values=[v for i in range(w*h) for v in (-10+(i*17%147),8,-6,.25)]
    inp.write_bytes(struct.pack("<"+"f"*len(values),*values))
    args=[w,h,mode,r,s,detail,mid,iscale,scale]
    out=subprocess.run([str(TARGET/"oracle.exe"),*map(str,args),str(inp)],
                       env=ENV,cwd=TARGET,capture_output=True,check=True,timeout=600)
    assert len(out.stdout)==len(values)*4
    (TARGET/(name+".out.f32")).write_bytes(out.stdout)
    cases.append(name+" "+" ".join(map(str,args)))
(TARGET/"cases.txt").write_text("\n".join(cases)+"\n")



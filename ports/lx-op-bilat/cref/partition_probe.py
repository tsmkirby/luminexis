"""Demonstrate that the shipped bilateral output follows its logical slice count."""
from pathlib import Path
import os
import subprocess
import struct

HERE=Path(__file__).resolve().parent
TARGET=HERE.parent/"target"/"oracle"
BUILD=Path("C:/Dev/LUMINEXIS/spikes/s4_dt_build/build")
env=dict(os.environ,PATH=r"C:\msys64\ucrt64\bin;"+str(BUILD/"bin")+";"+os.environ["PATH"])
observed_bilateral_difference=False
for line in (TARGET/"cases.txt").read_text().splitlines():
    name,*args=line.split()
    if name not in ("0-17x19-gradient-0","1-31x33-noise-1","1-129x97-leica"):
        continue
    expected=(TARGET/(name+".out.f32")).read_bytes()
    for threads in (1,6):
        result=subprocess.run([str(TARGET/"oracle.exe"),*args,str(TARGET/(name+".in.f32"))],
                              env=dict(env,BILAT_ORACLE_THREADS=str(threads)),cwd=TARGET,
                              capture_output=True,check=True,timeout=600)
        assert len(result.stdout)==len(expected)
        differences=sum(a!=b for a,b in zip(struct.iter_unpack("<I",result.stdout),
                                            struct.iter_unpack("<I",expected)))
        print(name,threads,"threads:",differences,"different lanes")
        if threads==6 or name.startswith("1"):
            assert differences==0
        else:
            observed_bilateral_difference |= differences>0

assert observed_bilateral_difference, "no bilateral case exposed the partition dependence"


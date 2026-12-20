"""Decode a full-resolution Leica working copy into a linear 16-bit PPM."""
import hashlib
from pathlib import Path
import subprocess
import os

HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
RAW=ROOT/"bench/work/corpus/leica.dng"
TARGET=HERE.parent/"target"/"oracle"
BIN=Path("C:/msys64/ucrt64/bin")
TARGET.mkdir(parents=True,exist_ok=True)
before=hashlib.sha256(RAW.read_bytes()).hexdigest()
try:
    with (TARGET/"leica.ppm").open("wb") as output:
        subprocess.run([str(BIN/"dcraw_emu.exe"),"-w","-4","-o","1","-t","0","-Z","-",str(RAW)],
                       cwd=TARGET,env=dict(os.environ,PATH=str(BIN)+";"+os.environ["PATH"]),
                       stdout=output,check=True,timeout=600)
finally:
    assert hashlib.sha256(RAW.read_bytes()).hexdigest()==before
    print("RAW SHA-256 unchanged:",before)

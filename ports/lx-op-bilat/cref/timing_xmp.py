"""Generate explicit default-mode and bilateral XMPs for external darktable-cli."""
from pathlib import Path
import struct
import sys

HERE=Path(__file__).resolve().parent
ROOT=HERE.parents[2]
sys.path.insert(0,str(ROOT/"bench"))
from make_xmp import make_xmp
TARGET=HERE.parent/"target"/"oracle"
TARGET.mkdir(parents=True,exist_ok=True)
for name,mode,r,s in (("laplacian",1,.5,.5),("bilateral",0,20,50)):
    make_xmp(TARGET/f"leica-{name}.xmp", [("bilat",3,struct.pack("<I4f",mode,r,s,.25,.5).hex())])

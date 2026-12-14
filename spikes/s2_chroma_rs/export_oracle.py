"""Export deterministic raw-f32 fixtures from the read-only ChromaScope oracle."""
import json, sys
from pathlib import Path
import numpy as np
from PIL import Image

ROOT = Path(r"C:\Dev\ChromaScope")
sys.path.insert(0, str(ROOT))
from chromascope.color import srgb_decode, SRGB_TO_XYZ, xyz_to_oklab, lab_to_lch
from chromascope.color.wheel import oklab_to_wheel, wheel_to_oklab
from chromascope.harmony import ColourProbe, fit_relationships
from chromascope.harmony.probe import measured_weights
from chromascope.models import Intent
from chromascope.looks import library, look_lut, apply_look

OUT = Path(__file__).parent / "fixtures"
OUT.mkdir(exist_ok=True)
manifest = {"files": {}, "notes": {"dtype": "<f4", "oracle": str(ROOT)}}
def save(name, array):
    a = np.asarray(array, dtype="<f4", order="C")
    a.tofile(OUT / (name + ".f32"))
    manifest["files"][name] = {"shape": list(a.shape), "dtype": "<f4"}

rng = np.random.default_rng(20261213)
edge = np.array([[0,0,0],[1,1,1],[.5,.5,.5],[.18,.18,.18],[1,0,0],[0,1,0],[0,0,1],[1,1,0],[0,1,1],[1,0,1]], np.float32)
rgb = np.concatenate((edge, rng.random((10000,3), dtype=np.float32)))
lin = srgb_decode(rgb)
xyz = lin @ SRGB_TO_XYZ.T.astype(np.float32)
lab = xyz_to_oklab(xyz)
L,C,h = lab_to_lch(lab)
save("colour_srgb", rgb); save("colour_linear", lin); save("colour_xyz", xyz)
save("colour_oklab", lab); save("colour_oklch", np.stack((L,C,h),-1)); save("colour_wheel", oklab_to_wheel(h))
w = np.arange(360, dtype=np.float64)
save("wheel_input", w); save("wheel_oklab", wheel_to_oklab(w)); save("wheel_roundtrip", oklab_to_wheel(wheel_to_oklab(w)))
astr = np.asarray(Image.open(ROOT / "tests/data/astronaut.png").convert("RGB"), np.float32) / 255
syn1 = rng.random((96,128,3), dtype=np.float32)
yy,xx = np.mgrid[:96,:128]; syn2 = np.stack((xx/127, yy/95, ((xx//12+yy//9)%2).astype(np.float32)), -1).astype(np.float32)
images = {"astronaut": astr, "synthetic_random": syn1, "synthetic_bands": syn2}
intent = Intent()
for name, im in images.items():
    image_xyz = srgb_decode(im) @ SRGB_TO_XYZ.T.astype(np.float32)
    save(name+"_xyz", image_xyz)
    p = ColourProbe(image_xyz)
    weights = measured_weights(p, intent)
    fits = fit_relationships(weights)
    save(name+"_hist", weights)
    save(name+"_fits", [[f.score, f.rotation] for f in sorted(fits, key=lambda f: f.harmony.value)])
    manifest["files"][name+"_fits"]["fit_names"] = [f.harmony.value for f in sorted(fits,key=lambda f:f.harmony.value)]
test = rng.random((64,64,3), dtype=np.float32)
save("lut_test_image", test)
for look in library()[:2]:
    key = "look_" + look.id.replace("-", "_")
    save(key+"_lut", look_lut(look.id))
    for strength in (1.0,.5): save(key+"_s"+str(strength), apply_look(test, look.id, strength=strength, colour_only=True))
manifest["files"]["astronaut_hist"]["source"] = "tests/data/astronaut.png"
(OUT / "manifest.json").write_text(json.dumps(manifest, indent=2), encoding="utf-8")
print(f"wrote {len(manifest['files'])} fixtures to {OUT}")

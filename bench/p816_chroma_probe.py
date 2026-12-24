"""P8-16: pick the "already highly saturated colours" scene by measured post-pipeline chroma.

The scout ranked embedded camera previews, but the comparison is made after darktable's default
pipeline (which includes sigmoid), and that pipeline compresses chroma a long way. This renders a
shortlist at 700 px and reports OKLCh chroma after the pipeline, so the scene is chosen by the
chroma the candidates will actually see.
"""
import hashlib
import subprocess
from pathlib import Path

import numpy as np
import tifffile

from p816_color import linear_to_oklch, srgb_decode
from p816_scenes import CORPUS, DT, ROOT

OUT = ROOT / "probe" / "chroma"
SHORTLIST = {
    "zve10-lantern": CORPUS / "rawspeed/sony/Sony_-_ZV-E10M2_-_12bit_(4_3).ARW",
    "e10-mint": CORPUS / "rawspeed/olympus/Olympus_-_E-10_-_16bit_(4_3).ORF",
    "z9-sculpture": CORPUS / "nikon/Nikon_-_Z_9_-_8bit_8bit_compressed_(3x2).NEF",
    "nx1-coaster": CORPUS / "rawspeed/samsung-phaseone/Samsung_-_NX1_-_14bit_(3_2).srw",
    "r5mk2-tomato": CORPUS / "libraw-extra/cr3-more/Canon_-_EOS_R5_Mark_II_-_CRAW_(3_2).CR3",
    "j2-blocks": CORPUS / "rawspeed/nikon/Nikon_-_1_J2_-_12bit_12bit_compressed_(Lossy_(type_2))_(3_2).NEF",
    "gr-paint": CORPUS / "rawspeed/dng/Ricoh_-_GR_-_12bit_(4_3).DNG",
    "r6-terracotta": CORPUS / "libraw-extra/cr3-more/Canon_-_EOS_R6_-_3_2.CR3",
    "nx1-sky": CORPUS / "rawspeed/samsung-phaseone/Samsung_-_NX1_-_14bit_(3_2).srw",
    "x100-arches": CORPUS / "rawspeed/fujifilm/Fujifilm_-_FinePix_X100_-_12bit_12bit_uncompressed_(3_2).RAF",
    "p40-family": CORPUS / "rawspeed/samsung-phaseone/Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ",
    "gfx-porch": CORPUS / "fujifilm/Fujifilm_-_GFX100S_-_14bit_14bit_lossless_compressed_(4_3).RAF",
}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def render(name, source):
    output = OUT / f"{name}.tif"
    if output.exists():
        return output
    before = digest(source)
    subprocess.run([str(DT).replace("\\", "/"), str(source).replace("\\", "/"),
                    str(output).replace("\\", "/"), "--icc-type", "SRGB", "--hq", "true",
                    "--apply-custom-presets", "false", "--width", "700", "--height", "700",
                    "--core", "--disable-opencl", "--configdir", str(OUT / "cfg").replace("\\", "/"),
                    "--cachedir", str(OUT / "cache").replace("\\", "/"), "--library", ":memory:",
                    "--conf", "write_sidecar_files=never",
                    "--conf", "plugins/imageio/format/tiff/bpp=16",
                    "--conf", "plugins/imageio/format/tiff/compress=0"],
                   capture_output=True, timeout=600, creationflags=0x08000000)
    assert digest(source) == before, source
    return output if output.exists() else None


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    rows = []
    for name, source in SHORTLIST.items():
        path = render(name, source)
        if path is None:
            print(f"{name:16} no render")
            continue
        image = tifffile.imread(path).astype(np.float64) / 65535.0
        _, chroma, _ = linear_to_oklch(srgb_decode(image[..., :3]))
        row = (name, float(chroma.mean()), float(np.percentile(chroma, 90)),
               float(np.percentile(chroma, 99)), float(chroma.max()),
               float((chroma > 0.12).mean()))
        rows.append(row)
        print(f"{name:16} mean {row[1]:.4f} p90 {row[2]:.4f} p99 {row[3]:.4f} max {row[4]:.4f} "
              f">0.12 {row[5] * 100:5.1f}%", flush=True)
    print("\nranked by mean chroma:")
    for row in sorted(rows, key=lambda r: r[1], reverse=True):
        print(f"  {row[0]:16} {row[1]:.4f}")


if __name__ == "__main__":
    main()

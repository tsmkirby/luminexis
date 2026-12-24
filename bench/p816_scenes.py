"""P8-16: the four corpus scenes, and the candidate definitions.

Four scenes, one per case the task names, chosen by measured statistics over the whole corpus
(`bench/p816_scout.py`, `p816_scout2.py`, `p816_scout3.py`) rather than by eye alone:

    portrait   Canon EOS R6 - a person's skin fills the frame; 54.5 % of pixels inside
               ChromaScope's skin-candidate gate, the highest share of the corpus.
    landscape  Samsung NX1 - blue sky (68.9 % of pixels) over an evergreen treeline, with a
               saturated green ride track and red cars.
    muted      Ricoh GR - chipped white paint on weathered wood; 100 % of pixels below OKLCh
               chroma 0.05.
    saturated  Olympus E-10 - backlit mint with a butterfly; 26.7 % of pixels above OKLCh
               chroma 0.15, the highest of the corpus.

Every candidate is rendered at the same long edge, and every measurement is made on the encoded
sRGB the photographer would see.
"""
from pathlib import Path

ROOT = Path("D:/Dev-temp/luminexis/P8-16")
CORPUS = Path("C:/Dev/LUMINEXIS_data/corpus")
SHARED = Path("C:/Dev/LUMINEXIS/spikes")
DT = SHARED / "s4_dt_build/install/bin/darktable-cli.exe"
GC = SHARED / "s5_greycard/target/release/greycard.exe"

# long edge of every render; 1.7 MP is enough for a design comparison and keeps the run cheap.
LONG_EDGE = 1600

SCENES = {
    "portrait": dict(
        path=CORPUS / "rawspeed/samsung-phaseone/Phase_One_-_P40+_-_IIQ_S_(4_3).IIQ",
        note="three women and a baby; 30.2 % skin-candidate share at mean S 0.27 after the pipeline"),
    "landscape": dict(
        path=CORPUS / "rawspeed/samsung-phaseone/Samsung_-_NX1_-_14bit_(3_2).srw",
        note="blue sky (68.9 % of pixels) over an evergreen treeline, saturated green track"),
    "muted": dict(
        path=CORPUS / "rawspeed/dng/Ricoh_-_GR_-_12bit_(4_3).DNG",
        note="chipped white paint on wood; every pixel below OKLCh chroma 0.05"),
    "saturated": dict(
        path=CORPUS / "rawspeed/sony/Sony_-_ZV-E10M2_-_12bit_(4_3).ARW",
        note="vivid red paper lantern; 10.1 % of pixels above chroma 0.12, max 0.221"),
}

# ---------------------------------------------------------------------------------------------------
# Candidates, one row per control.
#
# `engine` says who renders it:
#   dt      darktable's real module, in its real pipeline (exact; the module's own maths)
#   gc      GreyCard's real colour maths, on the shared darktable baseline (its export passes a
#           16-bit TIFF through unchanged, so only the vibrance/saturation operator differs)
#   design  the two OKLCh designs from `p816_design.py`, on the same baseline
#
# `plus` / `minus` are the nominal +60 and -60 settings on LUMINEXIS's -100..100 scale, expressed
# in each candidate's own units. Where a module has no negative direction, `symmetric` is False and
# only the positive render exists.
CANDIDATES = [
    dict(id="cbrgb-vibrance", engine="dt", module="colorbalancergb", control="vibrance",
         label="darktable color balance RGB, global vibrance",
         plus=0.6, minus=-0.6, symmetric=True,
         cite="spikes/s4_dt_build/src/src/iop/colorbalancergb.c:98 (param), :712-714 (math)"),
    dict(id="cbrgb-saturation", engine="dt", module="colorbalancergb", control="saturation",
         label="darktable color balance RGB, global saturation",
         plus=0.6, minus=-0.6, symmetric=True,
         cite="colorbalancergb.c:82 (param), :869-895 (math, darktable-UCS gamut soft clip)"),
    dict(id="dt-vibrance", engine="dt", module="vibrance", control="vibrance",
         label="darktable vibrance (deprecated, Lab)",
         plus=60.0, minus=0.0, symmetric=False,
         cite="vibrance.c:37-39 (param), :117-125 (math)"),
    dict(id="dt-velvia", engine="dt", module="velvia", control="vibrance",
         label="darktable velvia",
         plus=60.0, minus=0.0, symmetric=False,
         cite="velvia.c:41-45 (params), :167-196 (math)"),
    dict(id="dt-colorequal-sat", engine="dt", module="colorequal", control="saturation",
         label="darktable colour equalizer, saturation on all eight hue nodes",
         plus=1.3, minus=0.7, symmetric=True,
         cite="colorequal.c:114-124 (params), :1113 (SAT_EFFECT gain), :1799-1807 (node LUT)"),
    dict(id="gc-vibrance", engine="gc", module="color", control="vibrance",
         label="GreyCard vibrance",
         plus=0.6, minus=-0.6, symmetric=True,
         cite="spikes/s5_greycard/src/crates/greycard-edit/src/color.rs:62-73"),
    dict(id="gc-saturation", engine="gc", module="color", control="saturation",
         label="GreyCard saturation",
         plus=0.6, minus=-0.6, symmetric=True,
         cite="greycard-edit/src/color.rs:63,66"),
    dict(id="design-a-vibrance", engine="design", module="design-a", control="vibrance",
         label="OKLCh design A, ChromaScope skin gate (vibrance)",
         plus=0.6, minus=-0.6, symmetric=True,
         cite="design A, this document; skin gate from chromascope/analysis/skin.py:55-56"),
    dict(id="design-a-saturation", engine="design", module="design-a", control="saturation",
         label="OKLCh design A, ChromaScope skin gate (saturation)",
         plus=0.6, minus=-0.6, symmetric=True,
         cite="design A, this document"),
    dict(id="design-b-vibrance", engine="design", module="design-b", control="vibrance",
         label="OKLCh design B, gamut-aware roll-off (vibrance)",
         plus=0.6, minus=-0.6, symmetric=True,
         cite="design B, this document"),
    dict(id="design-b-saturation", engine="design", module="design-b", control="saturation",
         label="OKLCh design B, gamut-aware roll-off (saturation)",
         plus=0.6, minus=-0.6, symmetric=True,
         cite="design B, this document"),
]

CONTROLS = ("vibrance", "saturation")


def stem(scene, candidate_id, sign):
    return f"{scene}-{candidate_id}-{'plus' if sign > 0 else 'minus'}"

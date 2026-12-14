"""darktable-cli oracle harness. render(raw, xmp, out_profile, use_opencl) -> float32 ndarray (H,W,3).

out_profile: 'rec2020_linear' (32-bit float TIFF, linear Rec.2020, values may exceed [0,1]; returned as float32)
             'srgb16'         (16-bit sRGB TIFF; returned as float32 in 0..1 from uint16/65535)
Isolated configdir/cachedir/in-memory library inside this folder; sidecars never written; inputs are copied
into a work dir first so nothing is ever written beside the originals.
"""
import os, shutil, struct, subprocess, tempfile, time, hashlib, pathlib
import numpy as np, tifffile

HERE = pathlib.Path(__file__).resolve().parent
DT_CLI = os.environ.get("DT_CLI", r"C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe")
WORK = HERE / "work"
last_render_seconds = None

def _f(*v): return struct.pack("<%df" % len(v), *v).hex()
def exposure_params(ev):
    # dt_iop_exposure_params_t v7: mode,black,exposure,defl_pct,defl_target,comp_bias,comp_hilite_pres
    return struct.pack("<iffffii", 0, 0.0, ev, 50.0, -4.0, 0, 1).hex()
def colorbalancergb_params(sat_global):
    # v5 layout, defaults except weights/fulcra; saturation_global set
    v = dict(shadows_Y=0, shadows_C=0, shadows_H=0, midtones_Y=0, midtones_C=0, midtones_H=0,
             highlights_Y=0, highlights_C=0, highlights_H=0, global_Y=0, global_C=0, global_H=0,
             shadows_weight=1, white_fulcrum=0, highlights_weight=1, chroma_shadows=0, chroma_highlights=0,
             chroma_global=0, chroma_midtones=0, saturation_global=sat_global, saturation_highlights=0,
             saturation_midtones=0, saturation_shadows=0, hue_angle=0, brilliance_global=0,
             brilliance_highlights=0, brilliance_midtones=0, brilliance_shadows=0, mask_grey_fulcrum=0.1845,
             vibrance=0, grey_fulcrum=0.1845, contrast=0)
    return (struct.pack("<%df" % len(v), *v.values()) + struct.pack("<i", 1)).hex()

def make_xmp(path, ops):
    """ops: list of (operation, modversion, params_hex). auto-applied defaults stay active (auto_presets_applied=0)."""
    items = "".join(
        f'<rdf:li darktable:num="{i}" darktable:operation="{op}" darktable:enabled="1" darktable:modversion="{ver}" '
        f'darktable:params="{p}" darktable:multi_name="" darktable:multi_name_hand_edited="0" darktable:multi_priority="0" '
        f'darktable:blendop_version="14" darktable:blendop_params="gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ="/>'
        for i, (op, ver, p) in enumerate(ops))
    txt = f'''<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="XMP Core 4.4.0-Exiv2">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:darktable="http://darktable.sf.net/"
   darktable:xmp_version="5" darktable:raw_params="0" darktable:auto_presets_applied="0" darktable:history_end="{len(ops)}">
   <darktable:history><rdf:Seq>{items}</rdf:Seq></darktable:history>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
'''
    pathlib.Path(path).write_text(txt, encoding="utf-8")

def write_pinned_xmps(d=HERE / "xmp"):
    d.mkdir(exist_ok=True)
    make_xmp(d / "default.xmp", [])
    make_xmp(d / "exposure_p1ev.xmp", [("exposure", 7, exposure_params(1.0))])
    make_xmp(d / "cbrgb_sat_p25.xmp", [("colorbalancergb", 5, colorbalancergb_params(0.25))])

def render(raw, xmp=None, out_profile="rec2020_linear", use_opencl=False, timeout=600):
    global last_render_seconds
    raw = pathlib.Path(raw)
    job = pathlib.Path(tempfile.mkdtemp(dir=WORK_DIR()))
    src = job / raw.name
    shutil.copyfile(raw, src)                      # never touch the original / write beside it
    if xmp:
        shutil.copyfile(xmp, job / (raw.name + ".xmp"))
    out = job / "out.tif"; out_arg = out.as_posix()
    icc = "LIN_REC2020" if out_profile == "rec2020_linear" else "SRGB"
    bpp = "32" if out_profile == "rec2020_linear" else "16"
    cfg = HERE / "dtcfg"; cache = HERE / "dtcache"; cfg.mkdir(exist_ok=True); cache.mkdir(exist_ok=True)
    cmd = [DT_CLI, str(src)] + ([str(job / (raw.name + ".xmp"))] if xmp else []) + [out_arg,
           "--icc-type", icc, "--icc-intent", "RELATIVE_COLORIMETRIC", "--hq", "true", "--apply-custom-presets", "false",
           "--core", "--configdir", str(cfg), "--cachedir", str(cache), "--library", ":memory:",
           "--conf", "write_sidecar_files=never", "--conf", f"plugins/imageio/format/tiff/bpp={bpp}",
           "--conf", "plugins/imageio/format/tiff/compress=0",
           "--conf", f"opencl={'TRUE' if use_opencl else 'FALSE'}"]
    if not use_opencl: cmd += ["--disable-opencl"]
    t0 = time.perf_counter()
    with open(job / "stdout.txt", "wb") as so, open(job / "stderr.txt", "wb") as se:
        rc = subprocess.run(cmd, stdout=so, stderr=se, stdin=subprocess.DEVNULL, timeout=timeout,
                            creationflags=0x08000000).returncode
    last_render_seconds = time.perf_counter() - t0
    if rc != 0 or not out.exists():
        raise RuntimeError(f"darktable-cli rc={rc}: {(job/'stderr.txt').read_text(errors='ignore')[-500:]}")
    a = tifffile.imread(out)
    shutil.rmtree(job, ignore_errors=True)
    if a.dtype == np.uint16: a = a.astype(np.float32) / 65535.0
    return a.astype(np.float32)

def WORK_DIR():
    WORK.mkdir(exist_ok=True); return str(WORK)

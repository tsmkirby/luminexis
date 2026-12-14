import sys, struct, pathlib, numpy as np
sys.path.insert(0, r"C:\Dev\LUMINEXIS\spikes\s3_oracle")
import oracle
HERE = pathlib.Path(__file__).resolve().parent
FIX = pathlib.Path(r"C:\Dev\LUMINEXIS\spikes\s3_oracle\fixtures")
WB = {"leica_m10.dng": (2.0625, 1.0, 1.2421875), "canon_r6.cr3": (1.8027344, 1.0, 1.640625)}
def blob(op, ver, p, en):
    return (op, ver, p.hex(), en)
def make_xmp(path, ops):
    items = "".join(
        f'<rdf:li darktable:num="{i}" darktable:operation="{op}" darktable:enabled="{en}" darktable:modversion="{ver}" '
        f'darktable:params="{p}" darktable:multi_name="" darktable:multi_name_hand_edited="0" darktable:multi_priority="0" '
        f'darktable:blendop_version="14" darktable:blendop_params="gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ="/>'
        for i, (op, ver, p, en) in enumerate(ops))
    pathlib.Path(path).write_text(f'''<?xml version="1.0" encoding="UTF-8"?>
<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="XMP Core 4.4.0-Exiv2">
 <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
  <rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:darktable="http://darktable.sf.net/"
   darktable:xmp_version="5" darktable:raw_params="0" darktable:auto_presets_applied="0" darktable:history_end="{len(ops)}">
   <darktable:history><rdf:Seq>{items}</rdf:Seq></darktable:history>
  </rdf:Description>
 </rdf:RDF>
</x:xmpmeta>
''', encoding="utf-8")
def pinned(name):
    r, g, b = WB[name]
    wb = struct.pack("<ffffi", r, g, b, g, 0)                       # temperature v4, preset AS_SHOT
    hl = struct.pack("<ifffffiiffif", 0, 1.0, 0.0, 0.0, 1.0, 0.0, 30, 3, 0.4, 2.0, 0, 0.0)  # highlights v4: CLIP
    cm = struct.pack("<24f6i4i4fii", *([1,0,0,0, 0,1,0,0, 0,0,1,0] + [0]*12), 0,0,0,0,0,0, 0,0,0,1, 0.333,0.333,5003.0,1.0, 1, 2)
    ex = oracle.exposure_params(0.7)
    ex = struct.pack("<iffffii", 0, -0.000244140625, 0.7, 50.0, -4.0, 1, 1)
    return [("temperature", 4, wb, 1), ("highlights", 4, hl, 1), ("channelmixerrgb", 3, cm, 0), ("exposure", 7, ex, 1)]
if __name__ == "__main__":
    for name in WB:
        p = HERE / "xmp" / (name.split(".")[0] + "_pinned.xmp")
        make_xmp(p, [(a, b, c.hex() if isinstance(c, bytes) else c, d) for a, b, c, d in pinned(name)])
        for tag, xmp in (("stock", None), ("pinned", p)):
            for prof in ("rec2020_linear", "srgb16"):
                a = oracle.render(FIX / name, xmp, prof, use_opencl=False)
                np.save(HERE / "ref" / f"{name.split('.')[0]}_{tag}_{prof}.npy", a)
                print(name, tag, prof, a.shape, a.dtype, a.mean(axis=(0, 1)), oracle.last_render_seconds, flush=True)

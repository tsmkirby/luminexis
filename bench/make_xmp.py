"""P4-01: generate the XMPs that switch individual darktable modules on.

Same envelope as spikes/s3_oracle/oracle.py:make_xmp; params are packed in the
module's introspection layout. No numpy needed.
"""
import pathlib, struct

HERE = pathlib.Path(__file__).resolve().parent
XMP = HERE / "work" / "xmp"

BLEND = "gz11eJxjYGBgkGAAgRNODESDBnsIHll8ALZBGQQ="


def f(*v):
    return struct.pack("<%df" % len(v), *v).hex()


def sharpen_params(radius=2.0, amount=0.5, threshold=0.5):
    # dt_iop_sharpen_params_t v1: radius, amount, threshold
    return f(radius, amount, threshold)


def colorequal_params(threshold=0.1, smoothing_hue=1.0):
    # dt_iop_colorequal_params_t v4: 32 x 4 bytes; gboolean at byte 24,
    # hue_shift last at byte 124. Node order red..magenta.
    body = struct.pack("<6f", threshold, smoothing_hue, 0.0, 1.0, 1.5, 1.0)
    body += struct.pack("<i", 1)                 # use_filter
    body += struct.pack("<8f", *([1.0] * 8))     # sat_*
    body += struct.pack("<8f", *([0.0] * 8))     # hue_*
    body += struct.pack("<8f", *([1.0] * 8))     # bright_*
    body += struct.pack("<f", 0.0)               # hue_shift
    assert len(body) == 128, len(body)
    return body.hex()


def colorbalancergb_params(sat_global=0.25):
    # v5 layout, defaults except saturation_global, plus saturation_formula
    v = dict(shadows_Y=0, shadows_C=0, shadows_H=0, midtones_Y=0, midtones_C=0, midtones_H=0,
             highlights_Y=0, highlights_C=0, highlights_H=0, global_Y=0, global_C=0, global_H=0,
             shadows_weight=1, white_fulcrum=0, highlights_weight=1, chroma_shadows=0, chroma_highlights=0,
             chroma_global=0, chroma_midtones=0, saturation_global=sat_global, saturation_highlights=0,
             saturation_midtones=0, saturation_shadows=0, hue_angle=0, brilliance_global=0,
             brilliance_highlights=0, brilliance_midtones=0, brilliance_shadows=0, mask_grey_fulcrum=0.1845,
             vibrance=0, grey_fulcrum=0.1845, contrast=0)
    return (struct.pack("<%df" % len(v), *v.values()) + struct.pack("<i", 1)).hex()


def make_xmp(path, ops):
    items = "".join(
        f'<rdf:li darktable:num="{i}" darktable:operation="{op}" darktable:enabled="1" '
        f'darktable:modversion="{ver}" darktable:params="{p}" darktable:multi_name="" '
        f'darktable:multi_name_hand_edited="0" darktable:multi_priority="0" '
        f'darktable:blendop_version="14" darktable:blendop_params="{BLEND}"/>'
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


if __name__ == "__main__":
    XMP.mkdir(parents=True, exist_ok=True)
    make_xmp(XMP / "sharpen.xmp", [("sharpen", 1, sharpen_params())])
    make_xmp(XMP / "colorequal.xmp", [("colorequal", 4, colorequal_params())])
    make_xmp(XMP / "colorbalancergb.xmp", [("colorbalancergb", 5, colorbalancergb_params())])
    print("wrote", *(p.name for p in sorted(XMP.glob("*.xmp"))))

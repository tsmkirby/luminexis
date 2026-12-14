import sys, io, struct, tifffile, glob
def tiffs_in(b):
    # scan for TIFF headers inside container (CR3 CMT boxes)
    for tag in (b"CMT1", b"CMT2", b"CMT3"):
        i = b.find(tag)
        if i > 4:
            sz = struct.unpack(">I", b[i-4:i])[0]
            yield tag.decode(), b[i+4:i-4+sz]
def bias_tags(buf, label):
    with tifffile.TiffFile(io.BytesIO(buf)) as t:
        for tg in t.pages[0].tags.values():
            if tg.code in (0x9204, 0x8822, 0xa405) or tg.name == "ExposureBiasValue":
                print(label, "main", hex(tg.code), tg.name, tg.value)
        for nm in ("ExifTag", "ExifIFD"):
            ifd = t.pages[0].tags.get("ExifTag")
        for k, v in t.pages[0].tags.items():
            if k == "ExifTag":
                for kk, vv in v.value.items():
                    if "Bias" in str(kk) or kk == 37380: print(label, "ExifIFD", kk, vv)
for p in sys.argv[1:]:
    print("==", p)
    b = open(p, "rb").read()
    if p.endswith("cr3"):
        for l, buf in tiffs_in(b):
            try: bias_tags(buf, l)
            except Exception as e: print(l, "err", e)
    else:
        try: bias_tags(b, "main")
        except Exception as e: print("err", e)

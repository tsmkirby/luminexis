import sys, io, struct, tifffile, glob, warnings, logging
logging.disable(logging.CRITICAL)
def tags_of(buf, offset_fix=0):
    with tifffile.TiffFile(io.BytesIO(buf)) as t:
        return {tg.code: tg.value for tg in t.pages[0].tags.values()}, t
def nikon_mn(b):
    with tifffile.TiffFile(io.BytesIO(b)) as t:
        ex = t.pages[0].tags["ExifTag"].value
        # ExifIFD dict: 37500 MakerNote undefined bytes
        mn = ex.get(37500) or ex.get("MakerNote")
        if isinstance(mn, str): mn = mn.encode("latin1")
        return ex, mn
for p in sorted(glob.glob(sys.argv[1] + "/*")):
    n = p.rsplit("/", 1)[-1]
    b = open(p, "rb").read()
    try:
        if p.endswith(".NEF"):
            ex, mn = nikon_mn(b)
            # Nikon type 3: "Nikon\0" ver(2) + 2 pad + TIFF header at +10
            with tifffile.TiffFile(io.BytesIO(bytes(mn[10:]))) as t:
                tg = {x.code: x.value for x in t.pages[0].tags.values()}
            print(n[:28], "ExposureBias", ex.get(37380), "ColorSpace(0x1e)", tg.get(0x1e), "ActiveDLighting(0x22)", tg.get(0x22))
        elif p.endswith("cr3"):
            i = b.find(b"CMT3"); sz = struct.unpack(">I", b[i-4:i])[0]
            buf = b[i+4:i-4+sz]
            with tifffile.TiffFile(io.BytesIO(buf)) as t:
                tg = {x.code: x.value for x in t.pages[0].tags.values()}
            print(n, "Canon 0x4018 LightingOpt", tg.get(0x4018), "| 0x4019 LiOp", tg.get(0x4019))
        else: print(n, "skipped (DNG, Leica)")
    except Exception as e: print(n[:28], "ERR", repr(e)[:150])

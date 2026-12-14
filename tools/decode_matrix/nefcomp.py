import io, glob, tifffile, logging
logging.disable(logging.CRITICAL)
for p in sorted(glob.glob("work/files/*.NEF")):
    b = open(p, "rb").read()
    with tifffile.TiffFile(io.BytesIO(b)) as t:
        pg = t.pages[0]
        ex = pg.tags["ExifTag"].value; mn = ex.get(37500) or ex.get("MakerNote")
        if isinstance(mn,str): mn = mn.encode("latin1")
        subs = []
        for ifd in (pg.tags.get("SubIFDs").value if "SubIFDs" in pg.tags else []):
            try:
                with tifffile.TiffFile(io.BytesIO(b)) as t2:
                    t2.filehandle.seek(ifd); pp = tifffile.TiffPage(t2, index=(0,)) if False else None
            except Exception: pass
    with tifffile.TiffFile(io.BytesIO(bytes(mn[10:]))) as m:
        tg = {x.code: x.value for x in m.pages[0].tags.values()}
    print(p.split("/")[-1][:28], "NEFCompression(0x93)=", tg.get(0x93), "BitsPerSample/0x8c?", tg.get(0x8c) is not None, "IFD0 comp", pg.compression, "subifds", len(pg.tags["SubIFDs"].value) if "SubIFDs" in pg.tags else 0)

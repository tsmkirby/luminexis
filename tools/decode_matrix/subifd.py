import tifffile, glob, logging
logging.disable(logging.CRITICAL)
for p in sorted(glob.glob("work/files/*Z_*.NEF")):
    with tifffile.TiffFile(p) as t:
        for sub in t.pages[0].pages:
            try:
                n = sub.databytecounts and sum(sub.databytecounts)
                print(p.split("/")[-1][:24], "sub", sub.shape, sub.bitspersample, "compression", sub.compression, "bytes", n, "tags", [x for x in (50712,) if x in sub.tags])
            except Exception as e: print("err", e)

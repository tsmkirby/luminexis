"""Render each file with darktable-cli through spikes/s3_oracle/oracle.py (CPU, isolated cfg); capture time, dims and
the XMP embedded in the output TIFF (tag 700) which holds darktable's history (temperature/WB, exposure, crop, flip)."""
import sys, json, pathlib, re
sys.path.insert(0, r"C:\Dev\LUMINEXIS\spikes\s3_oracle")
import oracle, tifffile
cap = {}
_orig = tifffile.imread
def imread(p, *a, **k):
    with tifffile.TiffFile(p) as t:
        pg = t.pages[0]
        x = pg.tags.get(700)
        cap["xmp"] = x.value.decode("utf8", "replace") if isinstance(x.value, bytes) else str(x.value) if x else None
        cap["tags"] = {t_.name: str(t_.value)[:200] for t_ in pg.tags.values() if t_.code in (274, 256, 257)}
    return _orig(p, *a, **k)
tifffile.imread = imread
out = {}
for f in sorted(pathlib.Path(sys.argv[1]).iterdir()):
    cap.clear()
    try:
        a = oracle.render(f, None, "srgb16", False)
        out[f.name] = dict(ok=True, secs=oracle.last_render_seconds, shape=list(a.shape), xmp=cap.get("xmp"), tags=cap.get("tags"))
    except Exception as e:
        out[f.name] = dict(ok=False, secs=oracle.last_render_seconds, error=str(e)[-800:])
    print(f.name, out[f.name].get("ok"), out[f.name].get("secs"), out[f.name].get("shape"), flush=True)
json.dump(out, open("dt_results.json", "w"), indent=1)

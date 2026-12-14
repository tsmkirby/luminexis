import json, time, numpy as np, oracle
oracle.write_pinned_xmps()
R = {}
fx = {"leica_m10": "fixtures/leica_m10.dng", "canon_r6": "fixtures/canon_r6.cr3"}
xm = {"stock_noxmp": None, "default_xmp": "xmp/default.xmp", "exposure_p1ev": "xmp/exposure_p1ev.xmp", "cbrgb_sat_p25": "xmp/cbrgb_sat_p25.xmp"}
def md(a, b): return float(np.max(np.abs(a - b)))
def mean_abs(a, b): return float(np.mean(np.abs(a - b)))
for fn, fp in fx.items():
    for xn, xp in xm.items():
        k = f"{fn}/{xn}"; r = {}
        t = {}
        c1 = oracle.render(fp, xp, "rec2020_linear", False); t["cpu_1"] = oracle.last_render_seconds
        c2 = oracle.render(fp, xp, "rec2020_linear", False); t["cpu_2"] = oracle.last_render_seconds
        g1 = oracle.render(fp, xp, "rec2020_linear", True); t["gpu_1"] = oracle.last_render_seconds
        g2 = oracle.render(fp, xp, "rec2020_linear", True); t["gpu_2"] = oracle.last_render_seconds
        s = oracle.render(fp, xp, "srgb16", False); t["cpu_srgb16"] = oracle.last_render_seconds
        r["shape"] = list(c1.shape)
        r["cpu_repeat_maxabs"] = md(c1, c2)
        r["gpu_repeat_maxabs"] = md(g1, g2)
        r["cpu_vs_gpu_maxabs"] = md(c1, g1); r["cpu_vs_gpu_meanabs"] = mean_abs(c1, g1)
        r["cpu_vs_gpu_p99999"] = float(np.percentile(np.abs(c1 - g1), 99.999))
        r["mean_rgb_lin2020"] = c1.reshape(-1, 3).mean(0).tolist()
        r["srgb16_mean"] = float(s.mean())
        r["times_s"] = t
        R[k] = r; print(k, json.dumps(r), flush=True)
        if xn == "default_xmp": base = c1
        if fn == "leica_m10" and xn == "stock_noxmp": R["_stock_vs_defaultxmp_pending"] = 1
    json.dump(R, open("measurements.json", "w"), indent=1)
json.dump(R, open("measurements.json", "w"), indent=1)

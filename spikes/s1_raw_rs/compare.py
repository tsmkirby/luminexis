import numpy as np, sys, json, pathlib
H = pathlib.Path(__file__).resolve().parent
M2020_XYZ = np.array([[0.63695805,0.14461690,0.16888098],[0.26270021,0.67799807,0.05930172],[0.00000000,0.02807269,1.06098506]])
M_SRGB_XYZ = np.array([[0.41239080,0.35758434,0.18048079],[0.21263901,0.71516868,0.07219232],[0.01933082,0.11919478,0.95053215]])
M1 = np.array([[0.8189330101,0.3618667424,-0.1288597137],[0.0329845436,0.9293118715,0.0361456387],[0.0482003018,0.2643662691,0.6338517070]])
M2 = np.array([[0.2104542553,0.7936177850,-0.0040720468],[1.9779984951,-2.4285922050,0.4505937099],[0.0259040371,0.7827717662,-0.8086757660]])
def oklab(lin, m):
    xyz = lin.reshape(-1,3) @ m.T
    lms = np.cbrt(xyz @ M1.T)
    return lms @ M2.T
def de(a, b, m):
    A = oklab(a, m); B = oklab(b, m)
    return np.sqrt(((A-B)**2).sum(1)) * 100.0   # dE_OK scaled x100 (JND ~ 2)
def srgb_lin(v): v=np.clip(v,0,1); return np.where(v<=0.04045, v/12.92, ((v+0.055)/1.055)**2.4)
def stats(d):
    return dict(median=float(np.median(d)), mean=float(d.mean()), p95=float(np.percentile(d,95)), p99=float(np.percentile(d,99)), max=float(d.max()))
res = {}
for name in ("leica","canon"):
    for tag in ("stock","pinned","pinnednobias"):
        if not (H/"ref"/f"{ "leica_m10" if name=="leica" else "canon_r6"}_{tag}_srgb16.npy").exists(): continue
        ref = np.load(H/"ref"/f"{ 'leica_m10' if name=='leica' else 'canon_r6'}_{tag}_rec2020_linear.npy")
        mine = np.load(H/"out"/f"{name}_rec2020.npy")
        assert ref.shape == mine.shape, (ref.shape, mine.shape)
        b = 16
        def inner(x): return x[b:-b, b:-b]
        r = np.clip(ref,0,1); m = np.clip(mine,0,1)
        full = de(r, m, M2020_XYZ)
        inn = de(inner(r), inner(m), M2020_XYZ)
        refs = np.load(H/"ref"/f"{ 'leica_m10' if name=='leica' else 'canon_r6'}_{tag}_srgb16.npy")
        mys = np.load(H/"out"/f"{name}_srgb.npy")
        mys = np.round(mys*65535)/65535
        s_full = de(srgb_lin(refs), srgb_lin(mys), M_SRGB_XYZ)
        s_inn = de(srgb_lin(inner(refs)), srgb_lin(inner(mys)), M_SRGB_XYZ)
        res[f"{name}_{tag}"] = dict(rec2020_full=stats(full), rec2020_interior=stats(inn), srgb_full=stats(s_full), srgb_interior=stats(s_inn),
            mean_ref=ref.reshape(-1,3).mean(0).tolist(), mean_mine=mine.reshape(-1,3).mean(0).tolist(),
            maxabs=float(np.abs(ref-mine).max()), mean_abs=float(np.abs(ref-mine).mean()))
        print(name, tag, json.dumps({k:(v if not isinstance(v,dict) else {kk:round(vv,3) for kk,vv in v.items()}) for k,v in res[f"{name}_{tag}"].items() if k not in ('mean_ref','mean_mine')}))
        print("   mean ref", np.round(ref.reshape(-1,3).mean(0),4), "mine", np.round(mine.reshape(-1,3).mean(0),4))
json.dump(res, open(H/"compare_results.json","w"), indent=1)

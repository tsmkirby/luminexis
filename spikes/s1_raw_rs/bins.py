import numpy as np
from compare import de, M2020_XYZ, H
for nm,rf,mf in (("leica","leica_m10_pinned","leica"),("canon","canon_r6_pinnednobias","canon")):
    ref=np.clip(np.load(H/"ref"/f"{rf}_rec2020_linear.npy"),0,1)[16:-16,16:-16]; mine=np.clip(np.load(H/"out"/f"{mf}_rec2020.npy"),0,1)[16:-16,16:-16]
    d=de(ref,mine,M2020_XYZ); Y=(ref.reshape(-1,3)@M2020_XYZ[1])
    print(nm)
    for lo,hi in ((0,0.01),(0.01,0.05),(0.05,0.2),(0.2,0.5),(0.5,1.01)):
        m=(Y>=lo)&(Y<hi); 
        if m.sum(): print(f"  Y[{lo},{hi}) n={m.mean():.3f} median={np.median(d[m]):.3f} p99={np.percentile(d[m],99):.3f}")
    # signed channel ratio mine/ref in midtones
    m=(Y>0.1)&(Y<0.5); r=(mine.reshape(-1,3)[m]/ref.reshape(-1,3)[m]); print("  midtone ratio mine/ref median per channel",np.median(r,0))
    # top error locations (interior): fraction > 0.5
    print("  frac dE>0.5:",(d>0.5).mean(), "frac dE>1:",(d>1).mean())

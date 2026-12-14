import sys, struct, numpy as np, pathlib
sys.path.insert(0, r"C:\Dev\LUMINEXIS\spikes\s3_oracle"); sys.path.insert(0, r"C:\Dev\LUMINEXIS\spikes\s1_raw_rs")
import oracle, oracle_run as o
name="canon_r6.cr3"
ops=o.pinned(name)
ex=struct.pack("<iffffii",0,-0.000244140625,0.7,50.0,-4.0,0,0)
ops=[x if x[0]!="exposure" else ("exposure",7,ex,1) for x in ops]
p=o.HERE/"xmp"/"canon_r6_pinned_nobias.xmp"
o.make_xmp(p,[(a,b,c.hex(),d) for a,b,c,d in ops])
for prof in ("rec2020_linear","srgb16"):
    a=oracle.render(o.FIX/name,p,prof,use_opencl=False)
    np.save(o.HERE/"ref"/f"canon_r6_pinnednobias_{prof}.npy",a); print(prof,a.reshape(-1,3).mean(0))

"""S5: greycard export (CPU, defaults) vs darktable oracle default render, dE_OK in sRGB-encoded space."""
import sys, json, pathlib, subprocess, shutil, time, os, hashlib
import numpy as np, tifffile
sys.path.insert(0, r"C:\Dev\LUMINEXIS\spikes\s3_oracle")
import oracle
HERE = pathlib.Path(__file__).resolve().parent
FIX = pathlib.Path(r"C:/Users/tsmki/AppData/Local/Temp/claude/ff880137324c2f54/b3604184-b6e5-4642-8a0b-9a7b4f1e0e71/scratchpad/raw_dl")
EXE = HERE/"target/release/greycard.exe"
M1=np.array([[0.4122214708,0.5363325363,0.0514459929],[0.2119034982,0.6806995451,0.1073969566],[0.0883024619,0.2817188376,0.6299787005]])
M2=np.array([[0.2104542553,0.7936177850,-0.0040720468],[1.9779984951,-2.4285922050,0.4505937099],[0.0259040371,0.7827717662,-0.8086757660]])
def srgb2lin(c): return np.where(c<=0.04045,c/12.92,((c+0.055)/1.055)**2.4)
def oklab(lin): return np.cbrt(lin@M1.T)@M2.T
def sha(p): return hashlib.sha256(open(p,'rb').read()).hexdigest()
def stats(a,b):
    d=np.sqrt(((a-b)**2).sum(-1))*100  # dE_OK scaled x100 (OKLab L in 0..1)
    q=np.percentile(d,[50,95,99]); return dict(median=q[0],p95=q[1],p99=q[2],max=float(d.max()),mean=float(d.mean()))
out={}
for name in ["leica_m10.dng","canon_r6.cr3"]:
    src=FIX/name; h0=sha(src)
    job=HERE/"work"/name.split('.')[0]; job.mkdir(parents=True,exist_ok=True)
    cp=job/name; shutil.copyfile(src,cp)
    env=dict(os.environ, XDG_CONFIG_HOME=str(HERE/"cfg"), APPDATA=str(HERE/"cfg"), LOCALAPPDATA=str(HERE/"cfg"))
    o=job/"gc.tif"
    t=time.perf_counter()
    r=subprocess.run([str(EXE),"export",str(cp),o.as_posix(),"--no-sidecars","--cpu","--on-exists","overwrite"],env=env,capture_output=True,text=True,stdin=subprocess.DEVNULL,creationflags=0x08000000)
    dt=time.perf_counter()-t
    print(name,"rc",r.returncode,round(dt,2),"s",r.stderr[-300:])
    gc=tifffile.imread(o); print(gc.dtype,gc.shape)
    gc=gc.astype(np.float64)/(65535.0 if gc.dtype==np.uint16 else 255.0)
    # darktable sRGB16
    dt_img=oracle.render(src,None,"srgb16",False); odt=oracle.last_render_seconds
    dt_img=dt_img.astype(np.float64)
    print("shape gc",gc.shape,"dt",dt_img.shape)
    h,w=min(gc.shape[0],dt_img.shape[0]),min(gc.shape[1],dt_img.shape[1])
    def cc(a): 
        y=(a.shape[0]-h)//2; x=(a.shape[1]-w)//2; return a[y:y+h,x:x+w,:3]
    gc=cc(gc); dt_img=cc(dt_img)
    res=stats(oklab(srgb2lin(gc)),oklab(srgb2lin(dt_img)))
    # also luminance-matched: scale-free check on mean OKLab L
    la,lb=oklab(srgb2lin(gc))[...,0].mean(),oklab(srgb2lin(dt_img))[...,0].mean()
    extra={}
    for tag,flags in (("gpu",[]),("agx_cpu",["--agx","--cpu"])):
        o2=job/(tag+".tif"); t=time.perf_counter()
        r2=subprocess.run([str(EXE),"export",str(cp),o2.as_posix(),"--no-sidecars","--on-exists","overwrite"]+(flags if flags else []),env=env,capture_output=True,text=True,stdin=subprocess.DEVNULL,creationflags=0x08000000)
        et=time.perf_counter()-t; extra[tag+"_seconds"]=et; extra[tag+"_rc"]=r2.returncode
        if tag=="agx_cpu":
            g2=tifffile.imread(o2).astype(np.float64)/65535.0; g2=cc(g2)
            extra["agx_vs_dt"]=stats(oklab(srgb2lin(g2)),oklab(srgb2lin(dt_img)))
        else:
            g3=cc(tifffile.imread(o2).astype(np.float64)/65535.0)
            extra["gpu_vs_cpu"]=stats(oklab(srgb2lin(g3)),oklab(srgb2lin(gc)))
    res.update(extra)
    res.update(meanL_gc=float(la),meanL_dt=float(lb),gc_seconds=dt,dt_seconds=odt,
               mean_rgb_gc=gc.mean((0,1)).tolist(),mean_rgb_dt=dt_img.mean((0,1)).tolist(),sha_before=h0,sha_after=sha(src))
    out[name]=res; print(json.dumps(res,indent=1))
json.dump(out,open(HERE/"compare.json","w"),indent=1)

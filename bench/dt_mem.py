"""Peak working set of one darktable-cli export, sampled from PowerShell.

  python bench/dt_mem.py <long_edge|full> <opencl:on|off> [runs]

Runs the same command as dt_bench.py and samples WorkingSet64 every 50 ms, so
the figure is comparable with lx-app's sampled peak in lx_bench.ps1.
"""
import json, pathlib, shutil, subprocess, sys, time

HERE = pathlib.Path(__file__).resolve().parent
WORK = HERE / "work"
DT = pathlib.Path(r"C:\Users\tsmki\AppData\Local\Programs\darktable\bin\darktable-cli.exe")
RAW = WORK / "corpus" / "leica.dng"

PS = (
    "param([int]$id)"
    "\n$p = Get-Process -Id $id -ErrorAction SilentlyContinue"
    "\nif ($p) { $p.PeakWorkingSet64 } else { 0 }"
)


def peak_of(pid_file):
    out = subprocess.run(
        ["powershell", "-NoProfile", "-Command",
         f"$p = Get-Process -Id {pid_file} -ErrorAction SilentlyContinue; if ($p) {{ $p.PeakWorkingSet64 }} else {{ 0 }}"],
        capture_output=True, text=True).stdout.strip()
    return int(out) if out.isdigit() else 0


def one(edge, ocl, rep, hq=True):
    src = WORK / "tmp" / f"mem_{rep}.dng"
    shutil.copyfile(RAW, src)
    out_tif = WORK / "out" / f"mem_{rep}.tif"
    cmd = [str(DT), src.as_posix(), out_tif.as_posix(),
           "--icc-type", "LIN_REC2020", "--icc-intent", "RELATIVE_COLORIMETRIC",
           "--hq", "true" if hq else "false", "--apply-custom-presets", "false",
           "--core", "--configdir", (WORK / "cfg").as_posix(),
           "--cachedir", (WORK / "cache").as_posix(), "--library", ":memory:",
           "--conf", "write_sidecar_files=never",
           "--conf", "plugins/imageio/format/tiff/bpp=32",
           "--conf", "plugins/imageio/format/tiff/compress=0",
           "--conf", f"opencl={'TRUE' if ocl else 'FALSE'}"]
    if edge:
        cmd[3:3] = ["--width", str(edge), "--height", str(edge)]
    if not ocl:
        cmd += ["--disable-opencl"]
    p = subprocess.Popen(cmd, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                         creationflags=0x08000000)
    peak = 0
    while p.poll() is None:
        try:
            v = peak_of(p.pid)
            peak = max(peak, v)
        except Exception:
            pass
        time.sleep(0.05)
    p.wait()
    if out_tif.exists():
        out_tif.unlink()
    src.unlink()
    return peak / (1024 * 1024)


def main():
    edge = None if sys.argv[1] == "full" else int(sys.argv[1].rstrip("e"))
    ocl = sys.argv[2] == "on"
    runs = int(sys.argv[3]) if len(sys.argv) > 3 else 5
    hq = not sys.argv[1].endswith("e")
    one(edge, ocl, "warm", hq)
    vals = [one(edge, ocl, str(i), hq) for i in range(runs)]
    vals.sort()
    label = (("full" if edge is None else f"{edge}px") + (" hq" if hq else " early"))
    print(json.dumps({"config": label, "opencl": ocl, "runs": runs,
                      "peak_mb": [round(v, 1) for v in vals],
                      "p50": round(vals[len(vals) // 2], 1), "min": round(vals[0], 1)}))


if __name__ == "__main__":
    main()

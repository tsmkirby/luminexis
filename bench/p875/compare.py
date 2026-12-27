"""Run the two release binaries offscreen, alternating seven pairs."""
import hashlib
import os
from pathlib import Path
import re
import statistics
import subprocess
import sys
import tempfile

work = Path(__file__).resolve().parents[1] / "work"
root = Path("D:/Dev-temp/luminexis/P8-75")
photos = {
    "d750": work / "corpus/d750.nef",
    "d850": work / "fullcorpus/nikon/Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
    "xt5": work / "fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF",
}


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def run(build, raw, edit):
    exe = root / build / "lx-app.exe"
    env = os.environ.copy()
    for key in ("LX_GPU", "LX_PIPELINE", "LX_EXPORT_CPU_FINALSCALE",
                "LX_BENCH_EXPORT_SHARPENING", "LX_BENCH_EXPORT_EDIT"):
        env.pop(key, None)
    with tempfile.TemporaryDirectory(dir=root, prefix="offscreen-") as tmp:
        env.update(LX_THREADS="32", LX_QUIET_CRASH="1", LX_BENCH_W="1920",
                   LX_BENCH_H="1080", LX_BENCH_SCALE="1", LX_TEST_RENDER_ENGINE="native-vulkan",
                   LX_DATA=tmp + "/data", LX_LIBRARY_STORE=tmp + "/catalogue")
        if edit == "frames":
            env["LX_ZOOM_EDITS"] = "plain mixer clarity mask"
            args = [exe, "--bench-zoom-drag", raw]
        else:
            env.update(LX_BENCH_EXPORT_EDIT=edit, LX_BENCH_EXPORT_PERCENT="50")
            args = [exe, "--bench-export", raw, tmp]
        proc = subprocess.run(args, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                              timeout=590, encoding="utf-8", errors="replace")
        log = proc.stdout
        if proc.returncode:
            raise RuntimeError(log[-3000:])
        if edit == "frames":
            values = {f"{name} {zoom}": float(ms) for name, zoom, ms in
                      re.findall(r"zoom-drag (\S+) (\S+) .*?p50=([\d.]+)", log)}
            if len(values) != 16:
                raise RuntimeError(log[-3000:])
            return values
        route = {"local": "masks", "defringe": "defringe"}.get(
            edit, "presence" if build == "a" else "finalscale=gpu linear")
        match = re.search(r"export_ms=([\d.]+) (\d+x\d+)", log)
        if not match or "Native Export: backend=gpu " + route not in log:
            raise RuntimeError(log[-3000:])
        return {edit + " " + match[2]: float(match[1])}


def compare(camera, edit):
    raw = photos[camera]
    rows = {}
    for pair in range(7):
        for build in ("ab" if pair % 2 == 0 else "ba"):
            before = digest(raw)
            try:
                values = run(build, raw, edit)
            finally:
                if digest(raw) != before:
                    raise RuntimeError(f"Source changed: {raw}")
            for key, ms in values.items():
                rows.setdefault((key, build), []).append(ms)
    for (key, build), times in sorted(rows.items()):
        if len(times) != 7:
            raise RuntimeError(f"Unmatched work: {key}")
        print(camera, key, build, statistics.median(times), min(times), max(times), flush=True)


if __name__ == "__main__":
    for camera in sys.argv[1:] or photos:
        for edit in ("texture", "clarity", "dehaze", "defringe", "local", "frames"):
            compare(camera, edit)

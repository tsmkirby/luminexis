"""Offscreen Exposure drags. One fresh process and settings directory per row.
Build lx-app with --features gpu-memory-test. Pass the executable, bench/work
and a scratch directory, then --cards 4 6 8 12 --cameras 750 850 xt5
--edits plain mixer dehaze clarity trio glow noise fringes radial
"""
import argparse
from collections import Counter
import hashlib
import os
from pathlib import Path
import re
import subprocess
import tempfile

PHOTOS = {
    "750": "corpus/d750.nef",
    "850": "fullcorpus/nikon/Nikon_-_D850_-_14bit_14bit_compressed_(Lossless)_(3x2).NEF",
    "xt5": "fullcorpus/fujifilm/Fujifilm_-_X-T5_-_14bit_14bit_compressed_(3_2).RAF",
}


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def report(log):
    live = idle = total = allocator = outside = 0
    new = Counter()
    steps = {}
    step = None
    for line in log.splitlines():
        if line.startswith("lx-step "):
            step = None if line.endswith(" end") else tuple(line.split()[2:])
            if step:
                steps[step] = []
        if m := re.search(r"allocated=(\d+) idle=(\d+)", line):
            a, b = map(int, m.groups())
            live, idle, total = max(live, a-b), max(idle, b), max(total, a)
        if m := re.search(r"allocated=(\d+) allocator=Some\((\d+)\)", line):
            a, b = map(int, m.groups())
            allocator, outside = max(allocator, b), max(outside, b-a)
        if m := re.search(r"pool new (.*) (\d+) allocated", line):
            label, size = m.groups()
            new[label] += int(size)
            if step:
                steps[step].append(int(size))
    print("MB live idle pool allocator outside", *(round(x/1e6) for x in
          (live, idle, total, allocator, outside)))
    print("created MB", [(k, round(v/1e6)) for k, v in new.most_common(10)])
    print("limit failures", log.count("lx-card OOM"), "CPU replay", log.count("using CPU for"))
    for view, ms in re.findall(r"zoom-drag \S+ (\S+) zoomed=\w+ p50=([\d.]+)", log):
        counts = [v for (label, i), v in steps.items() if label == view and int(i) > 0]
        print(view, ms, "ms", [len(v) for v in counts], "large",
              sum(x >= 1 << 20 for v in counts for x in v))


def run(args, card, camera, edit):
    raw = args.corpus / PHOTOS[camera]
    name = f"{card}-{camera}-{edit}"
    print(name, flush=True)
    with tempfile.TemporaryDirectory(dir=args.out) as tmp:
        env = dict(os.environ, LX_DATA=tmp+"/data", LX_LIBRARY_STORE=tmp+"/cat",
                   LX_BENCH_W="1920", LX_BENCH_H="1080", LX_BENCH_SCALE="1",
                   LX_THREADS="32", LX_PIPE_MEMORY="1", LX_QUIET_CRASH="1",
                   LX_TEST_RENDER_ENGINE="native-vulkan", LX_ZOOM_DRAG="exposure",
                   LX_ZOOM_EDITS=edit, LX_TEST_CARD_GIB=card)
        for key in ("LX_GPU", "LX_PIPELINE"):
            env.pop(key, None)
        before = digest(raw)
        try:
            proc = subprocess.run([args.exe, "--bench-zoom-drag", raw], env=env,
                                  stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                  timeout=590)
        finally:
            if digest(raw) != before:
                raise RuntimeError(f"Source changed {raw}")
        log = proc.stdout.decode(errors="replace")
        (args.out / (name+".log")).write_text(log, encoding="utf8")
        if (proc.returncode or log.count("zoom-drag ") < 4 or "panicked at" in log
                or "lx-memory pool new" not in log or "GPU validation or submission error" in log):
            raise RuntimeError(log[-1500:])
        report(log)


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    for field in ("exe", "corpus", "out"):
        p.add_argument(field, type=Path)
    p.add_argument("--cards", nargs="+", choices=["real", "4", "6", "8", "12"], default=["real"])
    p.add_argument("--cameras", nargs="+", choices=list(PHOTOS), default=["750", "850"])
    p.add_argument("--edits", nargs="+", default="plain mixer dehaze clarity trio".split())
    a = p.parse_args()
    a.out.mkdir(parents=True, exist_ok=True)
    for card in a.cards:
        for camera in a.cameras:
            for edit in a.edits:
                run(a, card, camera, edit)

"""P8-29 speed: real-engine wall time for each operator, against the same engine's identity render.

Neither engine's Windows release build reports a per-module clock: RawTherapee's `BENCHFUN`
(`rtengine/StopWatch.h:28`) and ART's inherited copy are compiled out of a release build, so the
per-module figure P8-16 took from darktable's `-d pipe` trace has no equivalent here. What is
measurable is the whole-process wall time of a 1600 px 16-bit TIFF round trip with the operator on
against the same round trip with it off, repeated, median of five. That difference is the operator
plus its noise, and it is an upper bound: process start, RAW-free decode, TIFF write and the
output ICC transform are all inside both terms.

    python bench/p829_speed.py
"""
import json
import statistics
import subprocess
import time
from pathlib import Path

from p829_rt_art import (ART, CANDIDATES, ENV, FRAMES, LOGS, P816, PROFILES, REVIEW, RT, SCENES,
                         art_profile, rt_profile)

BASE = P816 / "review" / "frames"
REPEATS = 5
OUT = REVIEW / "timing"


def timeit(binary, profile, source, output):
    command = [str(binary), "-o", str(output), "-p", str(profile), "-t", "-b16", "-Y", "-c",
               str(source)]
    started = time.perf_counter()
    code = subprocess.run(command, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                          stdin=subprocess.DEVNULL, env=ENV, timeout=900,
                          creationflags=0x08000000).returncode
    return round(time.perf_counter() - started, 4), code


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    rows = []
    for scene in SCENES:
        source = BASE / f"{scene}-baseline.tif"
        for engine, binary in (("rt", RT), ("art", ART)):
            empty = PROFILES / f"speed-{engine}-identity.{'pp3' if engine == 'rt' else 'arp'}"
            empty.write_text("[Version]\nAppVersion=%s\nVersion=%d\n"
                             % (("5.13", 353) if engine == "rt" else ("1.26.12", 1047)),
                             encoding="ascii")
            times = [timeit(binary, empty, source, OUT / "scratch.tif")[0]
                     for _ in range(REPEATS)]
            identity = statistics.median(times)
            rows.append(dict(scene=scene, engine=engine, candidate="identity",
                             median=identity, runs=times))
            print(f"{scene:10} {engine:3} {'identity':20} {identity:6.3f}s", flush=True)
            for candidate in CANDIDATES:
                if candidate["engine"] != engine:
                    continue
                profile = PROFILES / f"{candidate['id']}-plus." \
                                     f"{'pp3' if engine == 'rt' else 'arp'}"
                if not profile.is_file():
                    continue
                times = [timeit(binary, profile, source, OUT / "scratch.tif")[0]
                         for _ in range(REPEATS)]
                median = statistics.median(times)
                rows.append(dict(scene=scene, engine=engine, candidate=candidate["id"],
                                 median=median, runs=times, delta=round(median - identity, 4)))
                print(f"{scene:10} {engine:3} {candidate['id']:20} {median:6.3f}s "
                      f"delta {median - identity:+6.3f}s", flush=True)
    (OUT / "wall.json").write_text(json.dumps(rows, indent=1), encoding="utf8")
    scratch = OUT / "scratch.tif"
    if scratch.exists():
        scratch.unlink()
    print(f"\n{len(rows)} rows -> {OUT / 'wall.json'} "
          f"(median of {REPEATS}, 1600 px long edge, 16-bit TIFF, offscreen)")


if __name__ == "__main__":
    main()

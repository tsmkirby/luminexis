"""P8-34: render darktable reference thumbnails at our two library edges."""
import subprocess
import sys
import time
from pathlib import Path

DT = r"C:\Dev\LUMINEXIS\spikes\s4_dt_build\install\bin\darktable-cli.exe"
SCRATCH = Path(r"D:\Dev-temp\luminexis\P8-34\work\dtthumbs")


def main():
    sources = sys.argv[1:]
    (SCRATCH / "config").mkdir(parents=True, exist_ok=True)
    (SCRATCH / "cache").mkdir(parents=True, exist_ok=True)
    for source in sources:
        source = Path(source)
        for edge in (256, 1024):
            out = SCRATCH / f"{source.stem}-{edge}.tif"
            command = [DT, source.as_posix(), out.as_posix(), "--hq", "false",
                       "--width", str(edge), "--height", str(edge), "--icc-type", "SRGB",
                       "--core", "--configdir", (SCRATCH / "config").as_posix(),
                       "--cachedir", (SCRATCH / "cache").as_posix(),
                       "--library", ":memory:", "--disable-opencl", "-d", "perf"]
            started = time.perf_counter()
            result = subprocess.run(command, capture_output=True, text=True,
                                    creationflags=0x08000000, check=False)
            elapsed = time.perf_counter() - started
            timing = [line.strip() for line in result.stdout.splitlines()
                      if "pixel pipeline processing took" in line]
            print(f"{source.name} edge={edge} wall={elapsed:.3f}s "
                  f"{'ok' if out.is_file() else 'MISSING'} {timing}", flush=True)


if __name__ == "__main__":
    main()

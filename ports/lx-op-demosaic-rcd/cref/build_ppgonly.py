"""A driver for the shipped object's `demosaic_ppg` at any `margin`, so PPG's ring can be scored.

`cref/shipped.exe <in> <w> <h> <filters> <scaler> <out> 0` calls `demosaic_ppg` with the harness's
own `margin = 100000`, which is what the history's PPG choice uses. On the RCD path PPG runs at
`margin = RCD_BORDER = 10` (rcd.c:126), and that is the configuration that produces the outer ring
of every RCD result - including the whole of a narrow partial tile's ring, which is where the digest
gate's residual now sits.

This links the same globalized object with a driver that takes the margin as an argument, so the
port's `examples/ppgonly` can be compared against it directly.

    python cref/build_ppgonly.py       # writes cref/ppg_shipped.exe
    ppg_shipped.exe <in.f32> <w> <h> <filters> <scaler> <out.f32> <margin>
"""

import os
import subprocess

GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')

DRIVER = r'''
// Driver for the shipped object's `demosaic_ppg` at a chosen margin.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <malloc.h>
#include <stdint.h>

void demosaic_ppg(float *out, const float *in, int width, int height, uint32_t filters,
                  float thrs, int margin);

static float *read_f32(const char *path, long *n)
{
  FILE *f = fopen(path, "rb");
  if (!f) { fprintf(stderr, "open %s\n", path); exit(1); }
  fseek(f, 0, SEEK_END);
  long len = ftell(f);
  fseek(f, 0, SEEK_SET);
  float *p = _aligned_malloc((size_t)len, 64);
  if (fread(p, 1, (size_t)len, f) != (size_t)len) { fprintf(stderr, "read %s\n", path); exit(1); }
  fclose(f);
  *n = len / 4;
  return p;
}

int main(int argc, char **argv)
{
  if (argc < 8) { fprintf(stderr, "usage: in w h filters scaler out margin\n"); return 2; }
  long n = 0;
  float *in = read_f32(argv[1], &n);
  const int w = atoi(argv[2]), h = atoi(argv[3]);
  const uint32_t filters = (uint32_t)strtoul(argv[4], NULL, 0);
  // `rcd.c:126` and the harness both pass `thrs = 0.0f`, so the edge-aware median is off. The
  // fixture's scaler is not a PPG input at all; passing it here would switch the median on.
  const float thrs = 0.0f;
  (void)argv[5];
  const int margin = atoi(argv[7]);
  if (n < (long)w * h) { fprintf(stderr, "short input\n"); return 1; }

  float *out = _aligned_malloc((size_t)w * h * 4 * sizeof(float), 64);
  memset(out, 0, (size_t)w * h * 4 * sizeof(float));
  demosaic_ppg(out, in, w, h, filters, thrs, margin);

  FILE *f = fopen(argv[6], "wb");
  fwrite(out, sizeof(float), (size_t)w * h * 4, f);
  fclose(f);
  _aligned_free(out);
  _aligned_free(in);
  return 0;
}
'''


def main():
    glob = os.path.join(D, 'shipped_globals.obj')
    if not os.path.exists(glob):
        raise SystemExit('run cref/build_shipped.py first')
    src = os.path.join(D, 'ppg_driver.c')
    open(src, 'w').write(DRIVER)
    env = dict(os.environ)
    env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
    out = os.path.join(D, 'ppg_shipped.exe')
    cmd = [GCC, '-O2', '-std=c99', '-fopenmp', '-Wl,--allow-multiple-definition',
           src, os.path.join(D, 'shipped_stubs.c'), glob, '-o', out, '-lm']
    p = subprocess.run(cmd, cwd=D, env=env, capture_output=True, text=True)
    if p.returncode:
        print(p.stdout[-3000:])
        print(p.stderr[-3000:])
        raise SystemExit('link failed')
    print('built', out)


main()

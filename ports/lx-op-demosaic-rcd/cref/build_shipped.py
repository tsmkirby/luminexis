"""A driver for the *shipped* object itself: `rcd_demosaic` from the bytes that ship.

Every other reference in `cref/` recompiles darktable's sources and then argues that the result
is the shipped code. P4-37 §1 settled that argument at the level of the whole translation unit's
`.text` (byte identical). This removes the argument for the two functions the port transcribes:
`objcopy --globalize-symbol` makes the shipped object's own `rcd_demosaic` and `demosaic_ppg`
externally visible, a generated stub file binds the ~120 GUI/OpenCL/cache references the object
carries, and the driver calls those exact bytes.

So `tests/cref-ship.json` can be described without any claim about flags: it is the output of
`libdemosaic`'s own `rcd_demosaic`, the function P4-37 §1 showed is what darktable runs.

    python cref/build_shipped.py          # writes cref/shipped.exe
    shipped.exe <in.f32> <w> <h> <filters> <scaler> <out.f32> [method]

`method` is the committed method: 5 (RCD) and 0 (PPG) are served here. The two passthrough
methods are inlined into `process` in the shipped object and have no symbol to call; the port
already reproduces both captures in all four lanes, so `served.txt` drops them from this table
and `the_passthrough_methods_are_exact_copies` keeps that oracle.
"""

import os
import subprocess
import sys

GCC = r'C:\msys64\ucrt64\bin\gcc.exe'
CRATE = r'C:\Dev\LUMINEXIS\ports\lx-op-demosaic-rcd'
D = os.path.join(CRATE, 'cref')
SHIPPED = ('C:/Dev/LUMINEXIS/spikes/s4_dt_build/build/lib/darktable/plugins/'
           'CMakeFiles/demosaic.dir/introspection_demosaic.c.obj')
WANTED = ('rcd_demosaic', 'demosaic_ppg')

DRIVER = r'''
// Driver for the shipped object: exactly the call `iop/demosaic.c`'s `process` makes.
//
// `process` allocates its output with `dt_iop_image_alloc`, which zeroes it (DM:761), and
// `rcd_demosaic` writes PPG's result over all four lanes before RCD's tiles overwrite their
// interiors - so the zeroing matters for the lanes neither pass writes, and is done here.
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <malloc.h>
#include <stdint.h>

void rcd_demosaic(float *out, const float *in, int width, int height, uint32_t filters,
                  float scaler);
void demosaic_ppg(float *out, const float *in, int width, int height, uint32_t filters,
                  float scaler, int median_thrs);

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
  if (argc < 7) { fprintf(stderr, "usage: in w h filters scaler out [method]\n"); return 2; }
  long n = 0;
  float *in = read_f32(argv[1], &n);
  const int w = atoi(argv[2]), h = atoi(argv[3]);
  const uint32_t filters = (uint32_t)strtoul(argv[4], NULL, 0);
  const float scaler = (float)atof(argv[5]);
  const int method = argc > 7 ? atoi(argv[7]) : 5;
  if (n < (long)w * h) { fprintf(stderr, "short input: %ld < %d\n", n, w * h); return 1; }

  float *out = _aligned_malloc((size_t)w * h * 4 * sizeof(float), 64);
  memset(out, 0, (size_t)w * h * 4 * sizeof(float));
  if (method == 0)
    demosaic_ppg(out, in, w, h, filters, 0.0f, 100000);
  else
    rcd_demosaic(out, in, w, h, filters, scaler);

  FILE *f = fopen(argv[6], "wb");
  fwrite(out, sizeof(float), (size_t)w * h * 4, f);
  fclose(f);
  _aligned_free(out);
  _aligned_free(in);
  return 0;
}
'''

# Bound by the C runtime, libm or libgomp, or never reached on the driver's path.
KNOWN = {
    '___chkstk_ms', 'malloc', 'free', 'memcpy', 'memset', 'strcmp', 'strlen', 'strncmp',
    'exp', 'expf', 'powf', 'logf', 'log', 'hypotf', 'fmaxf', 'fminf', 'fmax', 'fmin', 'sqrtf',
    'GOMP_parallel', 'GOMP_barrier', 'GOMP_atomic_start', 'GOMP_atomic_end',
    'omp_get_num_threads', 'omp_get_thread_num', 'omp_get_num_procs', 'omp_get_max_threads',
    '_aligned_malloc', '_aligned_free', '_aligned_recalloc', 'abort', 'fprintf', 'fopen',
    'fclose', 'fread', 'fwrite', 'fseek', 'ftell', 'atoi', 'atof', 'strtoul',
}

# These the demosaic path really calls, so they must work rather than return a dummy.
REAL = '''
// The allocation entry point is on the path: `rcd_demosaic` and `demosaic_ppg` take their tile
// scratch through `dt_alloc_align_float`, which is `dt_alloc_aligned(size)` plus
// `__builtin_assume_aligned(.., DT_CACHELINE_BYTES)` (common/darktable.h:583, 614-618).
//
// It zeroes. darktable's own does not, and `rcd.c` never clears `PQ_Dir`, `P_CDiff_Hpf` or
// `Q_CDiff_Hpf` (rcd.c:139-145) even though a partial tile's step 4.1 reads one row above and
// below what step 4.0 wrote - so in darktable those lanes are whatever the thread's previous
// tile left there, and which tile that was depends on the OpenMP scheduler
// (docs/tasks/P4-30-result.md section 4). Zeroing is the one change that makes the shipped
// machine code's answer a function of its input, which is what a committed digest table needs.
// It costs nothing measurable here: with and without the zeroing, the same 4,023 of 12,167,930
// lanes differ from the captures, on the synthetic whole-frame fixtures only.
#include <malloc.h>
#include <string.h>
void *dt_alloc_aligned(const size_t size)
{
  void *p = _aligned_malloc(size, 64);
  if (p) memset(p, 0, size);
  return p;
}
void dt_free_align(void *mem) { _aligned_free(mem); }
void dt_print_ext(const char *fmt, ...) { (void)fmt; }
void dt_print_pipe_ext(const char *fmt, ...) { (void)fmt; }
'''


def undefined(obj):
    out = subprocess.run(['nm', '-u', obj], capture_output=True, text=True).stdout
    names = []
    for line in out.splitlines():
        p = line.split()
        if p and p[0] == 'U':
            names.append(p[1] if len(p) == 2 else p[1])
    return names


def stubs(names):
    lines = [
        '// Generated by `cref/build_shipped.py`. Binds the shipped object\'s GUI, OpenCL, cache',
        '// and profile references so its `rcd_demosaic` and `demosaic_ppg` can be called',
        '// directly. None of them runs on the path the driver takes.',
        '#include <stddef.h>',
        '#include <stdint.h>',
        '',
        'static long long dt_stub_sink;',
        'static void *dt_stub_ptr = &dt_stub_sink;',
        '',
    ]
    seen = set()
    for name in names:
        if name in KNOWN or name in seen:
            continue
        seen.add(name)
        if name in ('dt_alloc_aligned', 'dt_free_align', 'dt_print_ext', 'dt_print_pipe_ext'):
            continue
        if name.startswith('__imp_'):
            # a PE import cell: the object loads the callee's address from it
            lines.append('void *%s = &dt_stub_ptr;' % name)
        else:
            lines.append('long long %s(void) { return dt_stub_sink; }' % name)
    lines.append('')
    lines.append(REAL)
    lines.append('')
    return '\n'.join(lines)


def main():
    glob = os.path.join(D, 'shipped_globals.obj')
    args = ['objcopy']
    for name in WANTED:
        args.append('--globalize-symbol=' + name)
    subprocess.run(args + [SHIPPED, glob], check=True)

    syms = undefined(glob)
    stub_src = os.path.join(D, 'shipped_stubs.c')
    driver_src = os.path.join(D, 'shipped_driver.c')
    open(driver_src, 'w').write(DRIVER)
    open(stub_src, 'w').write(stubs(syms))

    env = dict(os.environ)
    env['PATH'] = r'C:\msys64\ucrt64\bin;' + env.get('PATH', '')
    out = os.path.join(D, 'shipped.exe')
    cmd = [GCC, '-O2', '-std=c99', '-fopenmp', '-Wl,--allow-multiple-definition',
           driver_src, stub_src, glob, '-o', out, '-lm']
    p = subprocess.run(cmd, cwd=D, env=env, capture_output=True, text=True)
    if p.returncode:
        print(p.stdout[-4000:])
        print(p.stderr[-4000:])
        raise SystemExit('link failed')
    print('built', out)


main()

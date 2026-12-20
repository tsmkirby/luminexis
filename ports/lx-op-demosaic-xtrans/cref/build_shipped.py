"""Link the shipped darktable object; all generated files stay in target/cref."""
import pathlib
import subprocess
import os
import hashlib

D = pathlib.Path(__file__).resolve().parent
WORK = D.parent / 'target' / 'cref'
BIN = pathlib.Path('C:/msys64/ucrt64/bin')
BUILD = pathlib.Path('C:/Dev/LUMINEXIS/spikes/s4_dt_build/build')
SHIPPED = BUILD / 'lib/darktable/plugins/CMakeFiles/demosaic.dir/introspection_demosaic.c.obj'
LIBRARY = BUILD / 'bin/libdarktable.dll'
LIBRARY_SHA256 = 'ca14aa1fb650c9123f463485d9f0f7a482bab2e81efe39a68dcf13c2861ea456'


def run(tool, *args):
    env = dict(os.environ, PATH=str(BIN) + ';' + os.environ['PATH'])
    subprocess.run([str(BIN / (tool + '.exe')), *map(str, args)], check=True,
                   env=env, timeout=120)


def main():
    WORK.mkdir(parents=True, exist_ok=True)
    obj = WORK / 'shipped_globals.obj'
    digest = hashlib.sha256(SHIPPED.read_bytes()).hexdigest()
    assert digest == '8ec2cda53b0c0d330875a8c6f56c15198cd03caf074a0e86626954afc76822b0', 'unexpected shipped demosaic object'
    print('shipped object sha256:', digest)
    run('objcopy', '--globalize-symbol=xtrans_markesteijn_interpolate._omp_fn.0',
        '--globalize-symbol=xtrans_fdc_interpolate._omp_fn.0',
        '--globalize-symbol=demosaic_box3',
        '--globalize-symbol=passthrough_monochrome._omp_fn.0',
        '--globalize-symbol=passthrough_color._omp_fn.0',
        '--globalize-symbol=color_smoothing._omp_fn.0',
        '--globalize-symbol=dual_demosaic._omp_fn.0',
        '--globalize-symbol=dual_demosaic._omp_fn.1',
        '--globalize-symbol=_vng_lininterpolate', '--globalize-symbol=vng_interpolate',
        SHIPPED, obj)
    # Reuse RCD's generated binding list. Its dummy dt_iop_image_copy is replaced
    # by the real memcpy in our driver. The worker's other dependencies are CRT/OMP.
    source = (D.parent.parent / 'lx-op-demosaic-rcd/cref/shipped_stubs.c').read_text()
    source = '\n'.join(line for line in source.splitlines() if ' dt_iop_image_copy(' not in line)
    stub = WORK / 'shipped_stubs.c'
    stub.write_text(source)
    run('gcc', '-O2', '-std=c11', '-fopenmp', '-Wl,--allow-multiple-definition', D/'shipped_driver.c', stub, obj, '-o', WORK/'shipped.exe', '-lm')
    print('built', WORK/'shipped.exe')

if __name__ == '__main__':
    main()


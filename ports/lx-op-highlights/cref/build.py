"""Rebuild and compare the shipped highlights and distance-transform TUs."""
import hashlib
import json
import os
from pathlib import Path
import subprocess

cref = Path(__file__).resolve().parent
root = cref.parents[2]
build = root / 'spikes/s4_dt_build/build'
bin_dir = Path('C:/msys64/ucrt64/bin')
env = dict(os.environ, PATH=str(bin_dir) + ';' + str(build / 'bin') + ';' + os.environ['PATH'])
entries = json.loads((build / 'compile_commands.json').read_text())

def run(args, **kwargs):
    subprocess.run([str(a) for a in args], cwd=build, env=env, check=True, **kwargs)

for name, suffix in [('highlights', '/introspection_highlights.c'),
                     ('distance_transform', '/common/distance_transform.c'),
                     ('gaussian', '/common/gaussian.c'),
                     ('box_filters', '/common/box_filters.cc')]:
    entry = next(e for e in entries if e['file'].endswith(suffix))
    args = entry['command'].split()
    obj = cref / (name + '.obj')
    args[args.index('-o') + 1] = str(obj)
    run(args + ['-fdump-tree-optimized=' + str(cref / (name + '.gimple'))])
    for source, label in [(entry['output'], 'shipped'), (obj, 'rebuilt')]:
        section = cref / (name + '.' + label + '.text')
        run([bin_dir / 'objcopy.exe', '-O', 'binary', '-j', '.text', source, section])
        data = section.read_bytes()
        print(name, label, len(data), hashlib.sha256(data).hexdigest(), flush=True)
    assert (cref / (name + '.shipped.text')).read_bytes() == (cref / (name + '.rebuilt.text')).read_bytes()
    with (cref / (name + '.asm')).open('w') as out:
        run([bin_dir / 'objdump.exe', '-drwC', obj], stdout=out)
    if name == 'highlights':
        lines = (build / 'build.ninja').read_text().splitlines()
        idx = next(i for i, line in enumerate(lines) if line.startswith('build lib/darktable/plugins/libhighlights.dll:'))
        libs = next(line.split(' = ', 1)[1].split() for line in lines[idx:idx+12] if 'LINK_LIBRARIES = ' in line)
        run([args[0], '-shared', '-o', cref / 'highlights.dll', obj] + libs)
        flags = [a for a in args[:args.index('-include')] if a not in ('-Werror', '-Wfatal-errors')]
        run(flags + [cref / 'driver.c', '-o', cref / 'driver.exe', '-lintl', '-lglib-2.0'])

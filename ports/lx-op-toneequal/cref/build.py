import hashlib
import json
import os
import pathlib
import subprocess

root = pathlib.Path(__file__).resolve().parents[3]
d = pathlib.Path(__file__).resolve().parent
b = root / 'spikes/s4_dt_build/build'
env = dict(os.environ, PATH=r'C:\msys64\ucrt64\bin;' + str(b / 'bin') + ';' + os.environ['PATH'])
entries = json.loads((b / 'compile_commands.json').read_text())
for suffix, name in [('introspection_toneequal.c', 'toneequal'), ('gaussian.c', 'gaussian')]:
    entry = next(x for x in entries if x['file'].endswith('/' + suffix))
    args = entry['command'].split()
    obj = d / (name + '.obj')
    args[args.index('-o') + 1] = str(obj)
    def run(argv):
        subprocess.run([str(x) for x in argv], cwd=entry['directory'], env=env, check=True)
    run(args + ['-fdump-tree-optimized=' + str(d / (name + '.gimple'))])
    for path, label in [(entry['output'], 'shipped'), (obj, 'rebuilt')]:
        dst = d / (name + '.' + label + '.text')
        run([r'C:\msys64\ucrt64\bin\objcopy.exe', '-O', 'binary', '-j', '.text', path, dst])
        print(name, label, len(dst.read_bytes()), hashlib.sha256(dst.read_bytes()).hexdigest(), flush=True)
    assert (d / (name + '.shipped.text')).read_bytes() == (d / (name + '.rebuilt.text')).read_bytes()
    with (d / (name + '.asm')).open('w') as out:
        subprocess.run([r'C:\msys64\ucrt64\bin\objdump.exe', '-drwC', '-Mintel', str(obj)], env=env, check=True, stdout=out)

import os, subprocess, json, pathlib, hashlib
root=pathlib.Path(__file__).resolve().parents[3]
d=pathlib.Path(__file__).resolve().parent
b=root/'spikes/s4_dt_build/build'
env=dict(os.environ,PATH=r'C:\msys64\ucrt64\bin;'+str(b/'bin')+';'+os.environ['PATH'],OMP_NUM_THREADS='1')
entries=json.loads((b/'compile_commands.json').read_text())
def run(args): subprocess.run([str(x) for x in args],cwd=b,env=env,check=True)
for name in ('introspection_rgbcurve','curve_tools'):
    entry=next(x for x in entries if x['file'].endswith('/'+name+'.c'))
    args=entry['command'].split()
    obj=d/(name+'.obj')
    args[args.index('-o')+1]=str(obj)
    run(args+['-fdump-tree-optimized='+str(d/(name+'.gimple'))])
    for path,label in [(entry['output'],'shipped'),(obj,'real')]:
        dst=d/(name+'.'+label+'.text')
        run([r'C:\msys64\ucrt64\bin\objcopy.exe','-O','binary','-j','.text',path,dst])
        print(name,label,len(dst.read_bytes()),hashlib.sha256(dst.read_bytes()).hexdigest(),flush=True)
    assert (d/(name+'.real.text')).read_bytes()==(d/(name+'.shipped.text')).read_bytes()
# Re-link the exact module and a trace of the compensated nodes using the original libraries.
entry=next(x for x in entries if x['file'].endswith('/introspection_rgbcurve.c'))
args=entry['command'].split()
lines=(b/'build.ninja').read_text().splitlines()
idx=next(i for i,line in enumerate(lines) if line.startswith('build lib/darktable/plugins/librgbcurve.dll:'))
libs=next(line.split(' = ',1)[1].split() for line in lines[idx:idx+12] if 'LINK_LIBRARIES = ' in line)
run([args[0],'-shared','-o',d/'real.dll',d/'introspection_rgbcurve.obj']+libs)
flags=args[:args.index('-include')]
flags=[f for f in flags if f not in ('-Werror','-Wfatal-errors')]
run(flags+[d/'driver.c','-o',d/'driver.exe','-lintl'])
source=root/'spikes/s4_dt_build/src/src/iop/rgbcurve.c'
s=source.read_text()
needle='static void _generate_curve_lut('
s=s.replace(needle,'__declspec(dllexport) volatile float trace_nodes[3][20][2];\n'+needle,1)
needle='  // extrapolation for each curve (right hand side only):'
s=s.replace(needle,'  for(int ch=0;ch<3;ch++) for(int k=0;k<d->params.curve_num_nodes[ch];k++) { trace_nodes[ch][k][0]=curve_nodes[ch][k].x; trace_nodes[ch][k][1]=curve_nodes[ch][k].y; }\n'+needle,1)
trace=d/'trace_rgbcurve.c'; trace.write_text(s)
tu=d/'trace_tu.c'; tu.write_text(pathlib.Path(entry['file']).read_text().replace(source.as_posix(),trace.as_posix()))
args[args.index('-o')+1]=str(d/'trace.obj'); args[-1]=str(tu)
run(args); run([args[0],'-shared','-Wl,--export-all-symbols','-o',d/'trace.dll',d/'trace.obj']+libs)
import struct
for case in sorted((root/'ports/fixtures/rgbcurve/p463').iterdir()):
    meta=dict(line.split('=',1) for line in (case/'capture.txt').read_text().splitlines() if '=' in line)
    if meta['backend']=='opencl' or case.name=='special-inputs': continue
    expected=(case/'out.f32').read_bytes(); snapshot=(case/'piece.bin').read_bytes()
    at=536
    if struct.unpack_from('<i',snapshot,532)[0]>=0:
        size=struct.unpack_from('<i',snapshot,at+132)[0]; at+=208
        for _ in range(6): at+=4 if struct.unpack_from('<f',snapshot,at)[0]<0 else 4*size
    exp=snapshot[at:at+36]; at+=52
    tables=b''
    anchors=[]
    for _ in range(3):
        n=struct.unpack_from('<I',snapshot,at)[0]; at+=4
        anchors.append(snapshot[at:at+8*n]); at+=8*n
        tables+=snapshot[at:at+131072]; at+=131072
    for mode in ('real','trace'):
        dst=d/(case.name+'.'+mode+'.out')
        run([d/'driver.exe',d/(mode+'.dll'),case/'in.f32',case/'piece.bin',dst,meta['width'],meta['height']])
        actual=dst.read_bytes(); reference=expected+exp+tables
        print(case.name,mode,'pixels + commit byte exact',actual[:len(reference)]==reference,flush=True)
        assert actual[:len(reference)]==reference,case.name
        if mode=='trace':
            nodes=actual[len(reference):]
            assert len(nodes)==480
            for ch,anchor in enumerate(anchors):
                assert nodes[ch*160:ch*160+len(anchor)]==anchor,(case.name,ch)
            print(case.name,'active node trace byte exact',flush=True)


import os, subprocess, json, pathlib, hashlib
root=pathlib.Path(__file__).resolve().parents[3]
d=pathlib.Path(__file__).resolve().parent
b=root/'spikes/s4_dt_build/build'
env=dict(os.environ,PATH=r'C:\msys64\ucrt64\bin;'+str(b/'bin')+';'+os.environ['PATH'],OMP_NUM_THREADS='1')
entry=next(x for x in json.loads((b/'compile_commands.json').read_text()) if x['file'].endswith('/introspection_colorbalancergb.c'))
args=entry['command'].split()
def run(args): subprocess.run([str(x) for x in args],cwd=b,env=env,check=True)
obj=d/'real.obj'
args[args.index('-o')+1]=str(obj)
run(args+['-fdump-tree-optimized='+str(d/'real.gimple')])
for path,name in [(entry['output'],'shipped'),(obj,'real')]:
    dst=d/(name+'.text')
    run([r'C:\msys64\ucrt64\bin\objcopy.exe','-O','binary','-j','.text',path,dst])
    print(name,len(dst.read_bytes()),hashlib.sha256(dst.read_bytes()).hexdigest())
assert (d/'real.text').read_bytes()==(d/'shipped.text').read_bytes()
# Link the original compiler output against the same CMake libraries.
lines=(b/'build.ninja').read_text().splitlines()
idx=next(i for i,line in enumerate(lines) if line.startswith('build lib/darktable/plugins/libcolorbalancergb.dll:'))
libs=next(line.split(' = ',1)[1].split() for line in lines[idx:idx+12] if 'LINK_LIBRARIES = ' in line)
run([args[0],'-shared','-o',d/'real.dll',obj]+libs)
flags=args[:args.index('-o')]
flags=[flag for flag in flags if flag not in ('-Werror','-Wfatal-errors')]
# Avoid the forced module headers for the stand-alone driver.
flags=flags[:flags.index('-include')]
run(flags+[d/'driver.c','-o',d/'driver.exe','-lintl'])

import struct
fixtures=root/'ports/fixtures/colorbalancergb/p462'
for case in sorted(fixtures.iterdir()):
    meta=(case/'capture.txt').read_text()
    if 'backend=opencl' in meta or case.name=='special-inputs': continue
    fields=dict(line.strip('+ ').split('=',1) for line in meta.splitlines() if '=' in line)
    dst=d/(case.name+'.out')
    run([d/'driver.exe',d/'real.dll',case/'in.f32',case/'piece.bin',dst,fields['width'],fields['height'],'9fc0'])
    a=dst.read_bytes(); e=(case/'out.f32').read_bytes()
    n=sum(x!=y for x,y in zip(struct.iter_unpack('<f',a),struct.iter_unpack('<f',e)))
    print(case.name,n,'byte exact',a==e)
    assert a==e,case.name
# Build a traced TU, keeping the original build tree unmodified.
source=(root/'spikes/s4_dt_build/src/src/iop/colorbalancergb.c').read_text()
start=source.index('void process(')
end=source.index('\nvoid process_cl',start) if '\nvoid process_cl' in source[start:] else source.index('\nint process_cl',start)
body=source[start:end].replace("DT_OMP_FOR()", "DT_OMP_FOR(shared(trace_stages))",1)
taps=[('dt_apply_transposed_color_matrix(RGB, input_matrix_trans, LMS);','LMS',0),('LMS_to_Yrg(LMS, Yrg);','Yrg',1),('Yrg_to_Ych(Yrg, Ych);','Ych',2),('d->mask_grey_fulcrum, opacities, opacities_comp);','opacities',3),('gamut_check_Yrg(Ych);','Ych',4),('Ych_to_Yrg(Ych, Yrg);','Yrg',5),('Yrg_to_LMS(Yrg, LMS);','LMS',6),('LMS_to_gradingRGB(LMS, RGB);','RGB',7),('LMS_to_XYZ(LMS, XYZ_D65);','XYZ_D65',8)]
for needle,var,stage in taps:
    body=body.replace(needle,needle+f'\n    for(int trace_c=0;trace_c<4;trace_c++) trace_stages[{stage}][k+trace_c]={var}[trace_c];',1)
# Capture branch-native coordinates after adjustment and gamut mapping, then XYZ and output RGB.
body=body.replace('JC[1] = MAX(SO[0] * M_rot_inv[1][0] + SO[1] * M_rot_inv[1][1], 0.f);',
                  'JC[1] = MAX(SO[0] * M_rot_inv[1][0] + SO[1] * M_rot_inv[1][1], 0.f);\n    trace_stages[9][k+0]=JC[0]; trace_stages[9][k+1]=JC[1]; trace_stages[9][k+2]=h; trace_stages[9][k+3]=0.f;',1)
body=body.replace('// Project back to JzAzBz for real',
                  'trace_stages[10][k+0]=JC[0]; trace_stages[10][k+1]=max_C*cos_H; trace_stages[10][k+2]=max_C*sin_H; trace_stages[10][k+3]=0.f;\n      // Project back to JzAzBz for real',1)
body=body.replace('HCB[2] = MAX(M_rot_inv[1][0] * P_prime + M_rot_inv[1][1] * W_prime, 0.f);',
                  'HCB[2] = MAX(M_rot_inv[1][0] * P_prime + M_rot_inv[1][1] * W_prime, 0.f);\n      trace_stages[9][k+0]=HCB[0]; trace_stages[9][k+1]=HCB[1]; trace_stages[9][k+2]=HCB[2]; trace_stages[9][k+3]=0.f;',1)
body=body.replace('dt_UCS_HSB_to_JCH(HSB, JCH);',
                  'dt_UCS_HSB_to_JCH(HSB, JCH);\n      trace_stages[10][k+0]=JCH[0]; trace_stages[10][k+1]=JCH[1]; trace_stages[10][k+2]=JCH[2]; trace_stages[10][k+3]=0.f;',1)
body=body.replace('// Project back to D50 pipeline RGB',
                  'for(int trace_c=0;trace_c<4;trace_c++) trace_stages[11][k+trace_c]=XYZ_D65[trace_c];\n    // Project back to D50 pipeline RGB',1)
body=body.replace('dt_apply_transposed_color_matrix(XYZ_D65, output_matrix_trans, pix_out);',
                  'dt_apply_transposed_color_matrix(XYZ_D65, output_matrix_trans, pix_out);\n    for(int trace_c=0;trace_c<4;trace_c++) trace_stages[12][k+trace_c]=pix_out[trace_c];',1)
# Fine-grained UCS adjustment inputs and intermediates.
needle = 'dt_UCS_JCH_to_HCB(JCH, HCB);'
body=body.replace(needle,needle+'\n'+''.join(f'trace_stages[13][k+{i}]={v}; ' for i,v in enumerate(['HCB[0]','HCB[1]','HCB[2]','L_white'])),1)
trace_c=d/'trace_colorbalancergb.c' 
trace_c.write_text(source[:start]+'__declspec(dllexport) volatile float trace_stages[14][4*512*512];\n'+body+source[end:])
tu=d/'trace_tu.c'
tu.write_text(pathlib.Path(entry['file']).read_text().replace(str(root/'spikes/s4_dt_build/src/src/iop/colorbalancergb.c').replace('\\','/'),trace_c.as_posix()))
trace_args=args.copy()
trace_args[trace_args.index('-o')+1]=str(d/'trace.obj')
trace_args[-1]=str(tu)
run(trace_args)
run([args[0],'-shared','-Wl,--export-all-symbols','-o',d/'trace.dll',d/'trace.obj']+libs)
for case in sorted(fixtures.iterdir()):
    meta=(case/'capture.txt').read_text()
    if 'backend=opencl' in meta or case.name=='special-inputs': continue
    fields=dict(line.strip('+ ').split('=',1) for line in meta.splitlines() if '=' in line)
    dst=d/(case.name+'.traced')
    run([d/'driver.exe',d/'trace.dll',case/'in.f32',case/'piece.bin',dst,fields['width'],fields['height'],'9fc0'])
    a=dst.read_bytes(); e=(case/'out.f32').read_bytes()
    print('trace',case.name,'byte exact',a==e)
    assert a==e,case.name






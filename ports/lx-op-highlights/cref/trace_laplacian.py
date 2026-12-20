"""Trace Laplacian stages; replay must verify output against the uninstrumented TU."""
import json
import os
from pathlib import Path
import subprocess

cref = Path(__file__).resolve().parent
root = cref.parents[2]
build = root / 'spikes/s4_dt_build/build'
source = root / 'spikes/s4_dt_build/src/src/iop/highlights.c'
entry = next(e for e in json.loads((build/'compile_commands.json').read_text()) if e['file'].endswith('/introspection_highlights.c'))
env = dict(os.environ, PATH=r'C:\msys64\ucrt64\bin;' + str(build/'bin') + ';' + os.environ['PATH'])
lap = (source.parent/'hlreconstruct/laplacian.c').read_text()
lap = '''static void lap_dump(const char *name, const float *p, size_t n)
{
  const char *dir=getenv("LX_LAP_TRACE");
  if(!dir) return;
  char path[4096];
  snprintf(path,sizeof path,"%s/%s.c.f32",dir,name);
  FILE *f=fopen(path,"wb");
  if(!f) abort();
  fwrite(p,4,n,f);
  fclose(f);
}
''' + lap
def tap(marker, text):
    global lap
    assert lap.count(marker)==1,marker
    lap=lap.replace(marker,marker+'\n'+text)
tap('  _interpolate_and_mask(input, interpolated, clipping_mask, clips, wb, filters, width, height);', '  lap_dump("lap_rgb",interpolated,4*width*height);')
tap('  dt_box_mean(clipping_mask, height, width, 4, 2, 1);', '  lap_dump("lap_mask",clipping_mask,4*width*height);')
tap('  interpolate_bilinear(interpolated, width, height, ds_interpolated, ds_width, ds_height, 4);','  lap_dump("lap_ds",ds_interpolated,4*ds_width*ds_height); lap_dump("lap_dm",ds_clipping_mask,4*ds_width*ds_height);')
tap('    decompose_2D_Bspline(buffer_in, HF, buffer_out, width, height, mult, tempbuf, padded_size);', '    char tag[64]; sprintf(tag,"lap_low_%d_%d",variant,s); lap_dump(tag,buffer_out,4*width*height);')
tap('      heat_PDE_diffusion(HF, buffer_out, clipping_mask, reconstructed, width, height, mult, current_scale_type, first_order_factor);', '    sprintf(tag,"lap_wave_%d_%d",variant,s); lap_dump(tag,reconstructed,4*width*height);')
tap('  interpolate_bilinear(ds_interpolated, ds_width, ds_height, interpolated, width, height, 4);', '  lap_dump("lap_up",interpolated,4*width*height);')
trace_lap=cref/'trace_laplacian.c'
trace_lap.write_text(lap)
trace_src=cref/'trace_lap_highlights.c'
trace_src.write_text(source.read_text().replace('hlreconstruct/laplacian.c',trace_lap.as_posix()))
trace_tu=cref/'trace_lap_tu.c'
trace_tu.write_text(Path(entry['file']).read_text().replace(source.as_posix(),trace_src.as_posix()))
args=entry['command'].split()
obj=cref/'trace_lap.obj'
args[args.index('-o')+1]=str(obj)
args[-1]=str(trace_tu)
subprocess.run(args,cwd=build,env=env,check=True)
lines=(build/'build.ninja').read_text().splitlines()
idx=next(i for i,line in enumerate(lines) if line.startswith('build lib/darktable/plugins/libhighlights.dll:'))
libs=next(line.split(' = ',1)[1].split() for line in lines[idx:idx+12] if 'LINK_LIBRARIES = ' in line)
subprocess.run([args[0],'-shared','-o',cref/'trace_lap.dll',obj]+libs,cwd=build,env=env,check=True)

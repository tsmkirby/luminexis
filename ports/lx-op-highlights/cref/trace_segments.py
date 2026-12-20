"""Instrument completed segmentation stages without changing loop bodies."""
import json
import os
from pathlib import Path
import subprocess

cref = Path(__file__).resolve().parent
root = cref.parents[2]
build = root / 'spikes/s4_dt_build/build'
source = root / 'spikes/s4_dt_build/src/src/iop/highlights.c'
segsource = source.parent / 'hlreconstruct/segbased.c'
entry = next(e for e in json.loads((build / 'compile_commands.json').read_text())
             if e['file'].endswith('/introspection_highlights.c'))
env = dict(os.environ, PATH=r'C:\msys64\ucrt64\bin;' + str(build/'bin') + ';' + os.environ['PATH'])

def run(args):
    subprocess.run([str(a) for a in args],cwd=build,env=env,check=True)

seg = segsource.read_text()
seg = seg.replace('  if((anyclipped < 20)', '  fprintf(stderr, "trace clipped=%d all=%d\\n", anyclipped, has_allclipped);\n  if((anyclipped < 20)',1)
seg = seg.replace('  const gboolean do_masking', '  fprintf(stderr, "trace recovery=%d segments=%d,%d,%d\\n", do_recovery, isegments[0].nr, isegments[1].nr, isegments[2].nr);\n  const gboolean do_masking',1)
seg = seg.replace('    if(max_distance > 3.0f)', '    fprintf(stderr, "trace distance=%g\\n", max_distance);\n    if(max_distance > 3.0f)',1)
def tap(marker, text):
    global seg
    assert seg.count(marker)==1, marker
    seg=seg.replace(marker, marker+'\n'+text,1)
seg = '''static void trace_plane(const char *name, const float *p, size_t n)
{
  const char *dir = getenv("LX_TRACE_DIR");
  if(!dir) return;
  char path[4096];
  snprintf(path,sizeof path,"%s/%s.c.f32",dir,name);
  FILE *f=fopen(path,"wb");
  if(!f) abort();
  fwrite(p,4,n,f);
  fclose(f);
}
''' + seg
tap('    _masks_extend_border(tmp, pwidth, pheight, segall->border);',
    '    trace_plane("lum_input",tmp,pwidth*pheight);')
tap('    dt_gaussian_fast_blur(tmp, luminance, pwidth, pheight, 1.2f, 0.0f, 20.0f, 1);',
    '    trace_plane("luminance",luminance,pwidth*pheight);')
tap('    const float max_distance = dt_image_distance_transform(NULL, distance, pwidth, pheight, 1.0f, DT_DISTANCE_TRANSFORM_NONE);',
    '    trace_plane("distance",distance,pwidth*pheight);')
tap('      _masks_extend_border(recout, pwidth, pheight, segall->border);',
    '      trace_plane("initial_gradient",recout,pwidth*pheight);')
tap('      dt_gaussian_fast_blur(recout, gradient, pwidth, pheight, 1.2f, 0.0f, 20.0f, 1);',
    '      trace_plane("recovered",recout,pwidth*pheight); trace_plane("gradient",gradient,pwidth*pheight);')
seg = seg.replace('  float maxdist = 1.5f;', '  fprintf(stderr, "trace id=%u max=%g attenuation=%g bounds=%d,%d,%d,%d\\n", id, seg->val1[id], attenuate, xmin,xmax,ymin,ymax);\n  float maxdist = 1.5f;',1)
seg = seg.replace('  if(maxdist > 4.0f)', '  trace_plane(id==2 ? "ring2" : "ring", gradient, seg->width*seg->height);\n  if(maxdist > 4.0f)',1)
seg = seg.replace('    dt_box_mean(tmp, ymax-ymin, xmax-xmin, 1, MIN((int)maxdist, 15), 2);', '    dt_box_mean(tmp, ymax-ymin, xmax-xmin, 1, MIN((int)maxdist, 15), 2);\n    trace_plane(id==2 ? "box2" : "box", tmp, (ymax-ymin)*(xmax-xmin));',1)
trace_seg = cref/'trace_segbased.c'
trace_seg.write_text(seg)
trace_src=cref/'trace_highlights.c'
trace_src.write_text(source.read_text().replace('hlreconstruct/segbased.c',trace_seg.as_posix()))
trace_tu=cref/'trace_tu.c'
trace_tu.write_text(Path(entry['file']).read_text().replace(source.as_posix(),trace_src.as_posix()))
args=entry['command'].split()
obj=cref/'trace.obj'
args[args.index('-o')+1]=str(obj)
args[-1]=str(trace_tu)
run(args)
lines=(build/'build.ninja').read_text().splitlines()
idx=next(i for i,line in enumerate(lines) if line.startswith('build lib/darktable/plugins/libhighlights.dll:'))
libs=next(line.split(' = ',1)[1].split() for line in lines[idx:idx+12] if 'LINK_LIBRARIES = ' in line)
run([args[0],'-shared','-o',cref/'trace.dll',obj]+libs)

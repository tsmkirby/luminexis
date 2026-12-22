from pathlib import Path
import concurrent.futures,hashlib,json,re,subprocess
root=Path('D:/Dev-temp/luminexis/P5-35/review/scout')
paths=sorted(p for p in Path('bench/work/fullcorpus').rglob('*') if p.suffix.lower() in ('.cr3','.cr2','.nef','.dng','.arw','.raf'))
gm='C:/msys64/ucrt64/bin/gm.exe'
def scan(entry):
    i,p=entry
    with p.open('rb') as f: before=hashlib.file_digest(f,'sha256').hexdigest()
    data=p.read_bytes()
    spans=[]
    for m in re.finditer(b'\xff\xd8\xff[\xdb\xe0-\xef]',data):
        end=data.find(b'\xff\xd9',m.start()+4)
        if end>=0 and end-m.start()>16000: spans.append((end+2-m.start(),m.start()))
    for size,start in sorted(spans,reverse=True)[:5]:
        result=subprocess.run([gm,'convert','jpeg:-','-thumbnail','192x127',str(root/f'{i:02}.jpg')],input=data[start:start+size],capture_output=True)
        if result.returncode==0: break
    with p.open('rb') as f: after=hashlib.file_digest(f,'sha256').hexdigest()
    assert after==before
    return {'id':i,'path':p.as_posix(),'sha256_before':before,'sha256_after':after}
with concurrent.futures.ThreadPoolExecutor(4) as group:
    rows=list(group.map(scan,enumerate(paths)))
(root/'index.json').write_text(json.dumps(rows,indent=2))
for n in range(0,len(rows),30):
    inputs=[str(root/f'{i:02}.jpg') for i in range(n,min(n+30,len(rows))) if (root/f'{i:02}.jpg').exists()]
    subprocess.run([gm,'montage','-font','Arial','-label','%f',*inputs,'-tile','6x','-geometry','192x147+3+3',str(root/f'sheet-{n}.jpg')],check=True)

import os,sys,collections,re
root=sys.argv[1]
agg=collections.defaultdict(lambda:[0,0,0]) # crate -> [src,test,files]
ext=collections.Counter()
for d,ds,fs in os.walk(root):
    if '.git' in d.split(os.sep) or 'target' in d.split(os.sep): continue
    for f in fs:
        p=os.path.join(d,f); rel=os.path.relpath(p,root).replace(chr(92),'/')
        e=os.path.splitext(f)[1]
        if e not in('.rs','.slint','.wgsl','.py'): continue
        n=0;blk=False
        for l in open(p,encoding='utf8',errors='ignore'):
            s=l.strip()
            if not s or s.startswith('//'): continue
            n+=1
        top='/'.join(rel.split('/')[:2]) if rel.startswith(('crates','vendor')) else rel.split('/')[0]
        istest = '/tests/' in rel or rel.endswith('tests.rs') or '/benches/' in rel
        if e=='.rs':
            agg[top][1 if istest else 0]+=n; agg[top][2]+=1
        ext[(e,'test' if istest else 'src')]+=n
for k,v in sorted(agg.items()): print(k,v)
print(ext)

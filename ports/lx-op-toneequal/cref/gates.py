import os, pathlib, subprocess, sys, concurrent.futures
root=pathlib.Path(__file__).resolve().parents[1]
target=root/'target'/sys.argv[1]
label=sys.argv[2]
tests=['oracle','oracle_pixels','residual','stability','thread_invariance']
def run(pair):
    mode,test=pair
    env=dict(os.environ)
    if mode=='1': env['LX_THREADS']='1'
    else: env.pop('LX_THREADS',None)
    exe=next((target/'release/build').rglob(test+'-*.exe'))
    log=root/'target'/f'{label}-{mode}-{test}.log'
    with log.open('wb') as out:
        p=subprocess.Popen([str(exe),'--test-threads=1'],env=env,stdout=out,stderr=subprocess.STDOUT)
        try: code=p.wait(timeout=8)
        except subprocess.TimeoutExpired:
            p.kill()
            code='exit timeout'
    summary=[s for s in log.read_text(errors='replace').splitlines() if 'test result:' in s]
    print(mode,test,code,summary,flush=True)
    return bool(summary) and all('test result: ok.' in s for s in summary)
with concurrent.futures.ThreadPoolExecutor(max_workers=2) as pool:
    ok=list(pool.map(run,[(mode,test) for mode in ('1','unset') for test in tests]))
sys.exit(0 if all(ok) else 1)

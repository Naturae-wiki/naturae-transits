# Dump engine-cleaned curves for the 41 quiet candidates (sector 1) and the 100 planet stars.
import json, glob, os, subprocess, re
R='/Users/marchica/Progetti/naturae-transits'
B=R+'/target/release/naturae-transits'
q=json.load(open(R+'/validation/results/quiet-candidates.json'))
p=json.load(open(R+'/validation/results/planets.json'))
jobs=[]
for c in q['candidates']:
    if c['verdict']=='faint': continue
    jobs.append((c['tic'],c['sector']))
for s in p['stars']:
    jobs.append((s['tic'],s['sector']))
index={}
for tic,sec in jobs:
    fs=[f for f in glob.glob(f"{R}/validation/data/{tic}/*.fits") if f"-s{sec:04d}-" in f]
    assert len(fs)==1,(tic,sec,fs)
    out=f"clean/{tic}_s{sec}.csv"
    index[f"{tic}_{sec}"]=fs[0]
    if not os.path.exists(out):
        subprocess.run([B,'dump',fs[0],'--csv',out],check=True,capture_output=True)
json.dump(index,open('files.json','w'),indent=0)
print(len(index))

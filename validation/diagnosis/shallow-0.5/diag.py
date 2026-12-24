import json,csv,math,sys
S=sys.argv[1]
r=json.load(open(S+'/inject-base.json'))
nf={c['tic']:c['run']['noise_factor'] for c in r['clean']}
lc={}
def load(t):
    if t not in lc:
        rows=list(csv.DictReader(open(f"{S}/dump/{t}.csv")))
        lc[t]=[(float(x['time']),1/float(x['flux_err'])**2) for x in rows]
    return lc[t]
out=[]
for tr in r['trials']:
    if tr['kind']!='periodic' or tr['depth_ppm']!=500 or tr['period_days'] not in (7,12): continue
    P=tr['period_days'];d=tr['duration_days'];t0=tr['t_inj'];depth=500e-6
    pts=load(tr['tic']); ep={}
    for t,w in pts:
        ph=(t-t0+d/2)%P
        if ph<d*0.8+d*0.1 and ph>d*0.1:  # flat bottom
            e=math.floor((t-t0+d/2)/P); ep.setdefault(e,[0,0.0]); ep[e][0]+=1; ep[e][1]+=w
    W=sum(v[1] for v in ep.values())
    full=[e for e,v in ep.items() if v[0]> 0.5*d*0.8*720]
    snr=depth*math.sqrt(W)/nf[tr['tic']] if W else 0
    out.append((tr['recovered'],P,tr['tic'],len(full),round(snr,1),round(nf[tr['tic']],2)))
for o in sorted(out): print(*o)

import json,sys,collections
for f in sys.argv[1:]:
    r=json.load(open(f)); c=collections.defaultdict(lambda:[0,0]); flag=[0,0]
    for t in r['trials']:
        if t['kind']!='periodic': continue
        k=(t['depth_ppm'],t['period_days']); c[k][1]+=1; c[k][0]+=t['recovered']
        if t['recovered']:
            flag[1]+=1; s=t['run']['signal']; flag[0]+= bool(s and s.get('flags'))
    d=[k for k in c if k[0]==500 and k[1] in(7,12)]
    print(f.split('inject-')[1], ' '.join(f"{int(k[0])}@{k[1]:g}:{c[k][0]}" for k in sorted(c) if k[0]<=1000), '| 500@7+12:',sum(c[k][0] for k in d),'/',sum(c[k][1] for k in d),'| flagged binary',r['summary']['periodic_recovered_flagged_binary'],'of',r['summary']['periodic_recovered'])

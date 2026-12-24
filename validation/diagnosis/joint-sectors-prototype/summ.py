import json,sys,collections,statistics
rows=[json.loads(l) for l in open(sys.argv[1])]
print('stars',len(rows),'pairs',collections.Counter(tuple(r['sectors']) for r in rows))
q=[r for r in rows if r['quiet']]; print('quiet in all sectors',len(q))
c=collections.defaultdict(lambda:[0,0,0])
for r in q:
    for t in r['trials']:
        k=(t['depth_ppm'],t['period']); c[k][0]+=1; c[k][1]+=t['single']; c[k][2]+=t['joint']
for k in sorted(c): print('inject %g ppm %g d: single %d/%d joint %d/%d'%(k[0],k[1],c[k][1],c[k][0],c[k][2],c[k][0]))
s5=sum(c[k][1] for k in c if k[0]==500); j5=sum(c[k][2] for k in c if k[0]==500); n5=sum(c[k][0] for k in c if k[0]==500)
print('500 ppm 7+12: single %d/%d (%.0f%%) joint %d/%d (%.0f%%)'%(s5,n5,100*s5/max(n5,1),j5,n5,100*j5/max(n5,1)))
# false alarms
su=sum(1 for r in rows for s in r['single'] if s['signal'] and not s['signal']['binary'])
sa=sum(1 for r in rows for s in r['single'] if s['signal'])
ju=sum(1 for r in rows if r['joint'] and not r['joint']['binary']); ja=sum(1 for r in rows if r['joint'])
print('uninjected: single-sector periodic signals %d (unflagged %d) over %d star-sectors; joint %d (unflagged %d) over %d stars'%(sa,su,sum(len(r['single']) for r in rows),ja,ju,len(rows)))
for r in rows:
    if r['joint'] or any(s['signal'] for s in r['single']):
        print('  ',r['tic'],r['sectors'],'single:',[ (s['signal']['period'].__round__(3),s['signal']['binary']) if s['signal'] else None for s in r['single']],'joint:',(round(r['joint']['period'],4),r['joint']['binary'],r['joint']['flags']) if r['joint'] else None)
js=[r['joint_secs'] for r in rows]; ss=[r['single_secs']/len(r['sectors']) for r in rows]
print('time per star, joint: median %.0f s, max %.0f s; one sector alone: median %.1f s'%(statistics.median(js),max(js),statistics.median(ss)))

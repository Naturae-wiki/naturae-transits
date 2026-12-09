import json, numpy as np
from plots import D, load, segments
ev = sorted([(d['t0_btjd'], s['tic'], d) for s in D for d in s['dips']])
# single-linkage clusters at 0.1 d, only those with >=2 stars
cl = []; cur = [ev[0]]
for e in ev[1:]:
    if e[0] - cur[-1][0] <= 0.1: cur.append(e)
    else: cl.append(cur); cur = [e]
cl.append(cur)
# background info: per-star orbit edges, BKG rise
res = []
cache = {}
for c in cl:
    stars = sorted({x[1] for x in c})
    if len(stars) < 2: continue
    tc = float(np.mean([x[0] for x in c]))
    info = []
    for tic in stars:
        if tic not in cache: cache[tic] = load(tic)
        L = cache[tic]; r = L['r']; ok = L['ok']; t = L['t']
        seg = segments(t); edge = min(min(abs(tc - a), abs(tc - b)) for a, b in seg)
        tt = r['TIME'][ok]; bk = r['SAP_BKG'][ok]; med = np.median(bk)
        w = np.abs(tt - tc) < 0.15; base = (np.abs(tt - tc) > 0.3) & (np.abs(tt - tc) < 1.0)
        rise = float(np.max(bk[w]) / np.median(bk[base])) if w.any() and base.any() else None
        info.append(dict(tic=tic, edge_dist_d=round(float(edge), 3), bkg_ratio=None if rise is None else round(rise, 2)))
    res.append(dict(t_center=round(tc, 3), t_min=round(c[0][0], 3), t_max=round(c[-1][0], 3), n_dips=len(c), n_stars=len(stars), stars=stars, info=info))
json.dump(res, open('clusters_raw.json', 'w'), indent=1)
for r in res: print(r['t_center'], r['n_dips'], r['n_stars'], [(i['tic'], i['edge_dist_d'], i['bkg_ratio']) for i in r['info']])
print('orbit segments', segments(cache[res[0]['stars'][0]]['t']))
# global histogram of dip times 0.5 d bins
h, e = np.histogram([x[0] for x in ev], bins=np.arange(1682, 1712, 0.5))
print([(round(a,1), int(n)) for a, n in zip(e, h) if n])

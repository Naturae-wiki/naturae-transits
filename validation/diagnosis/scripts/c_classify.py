# Question C: classify each of the 83 dips by what the cleaned and raw curves show at its time.
from lib import *
q = quiet()
cls = {}
detail = []
for c in q:
    if not c['dips']: continue
    r = load_raw(c['tic'], 1)
    t, f, e, tr = clean_py(r['time'], r['flux'], r['err'], r['quality'])
    segs = segments(t)
    for d in c['dips']:
        x = d['t0_btjd']
        de = min(min(abs(x - a), abs(x - b)) for a, b in segs)
        near = np.abs(t - x) <= 0.5
        # trend curvature: is the 1-d median at a local minimum here (lowest within +-0.5 d)?
        trmin = tr[near].min(); trmax = tr[near].max()
        k = np.argmin(np.abs(t - x))
        at_min = (tr[k] - trmin) <= 0.25 * (trmax - trmin) and (trmax - trmin) > d['depth']
        # step in PDCSAP: big jump between adjacent 30-min medians within +-0.5 d
        if de <= 0.5: c_ = 'orbit edge (<=0.5 d)'
        elif 1347.70 <= x <= 1349.35: c_ = 'jitter window 1347.7-1349.35'
        elif at_min: c_ = 'minimum of slow variability (median-filter residual)'
        else: c_ = 'other (sub-day variability / feature)'
        cls.setdefault(c_, []).append((c['tic'], d['matches_periodic']))
        detail.append((c['tic'], round(x, 3), c_, round(d['depth'] * 1e6), round(float(trmax - trmin) * 1e6)))
for k, v in cls.items():
    print(f'{k:55s} {len(v):3d} dips ({sum(not m for _, m in v)} not matching periodic) on {len(set(t for t, _ in v))} stars')
json.dump(detail, open('c_classes.json', 'w'))

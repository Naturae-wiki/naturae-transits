# Question B with each star's own orbit edges (stars' last cadences differ by up to ~0.1 d).
from lib import *
q = quiet()
res = {x: [0, 0, 0.0] for x in [0.25, 0.5, 1.0]}
jit = [0, 0]
per_edge = {}
nstar = 0
for c in q:
    t, f, e = load_clean(c['tic'], 1); segs = segments(t)
    nstar += 1
    for x in res:
        m = np.zeros(len(t), bool)
        for a, b in segs: m |= (t <= a + x) & (t >= a) | (t >= b - x) & (t <= b)
        res[x][2] += m.mean() / 41
        for d in c['dips']:
            tt = d['t0_btjd']
            if any((a <= tt <= a + x) or (b - x <= tt <= b) for a, b in segs):
                res[x][0] += 1; res[x][1] += (not d['matches_periodic'])
    for d in c['dips']:
        for i, (a, b) in enumerate(segs):
            for nm, edge in [('start', a), ('end', b)]:
                if abs(d['t0_btjd'] - edge) <= 0.5:
                    per_edge.setdefault(f'orbit{i+1} {nm}', set()).add(c['tic'])
for x, (a, b, s) in res.items():
    print(f'orbit edges +-{x} d (own edges): data share {s:.3f}; dips {a}/83 ({a/83:.2f}), not matching {b}/50; rate ratio {a/83/s:.1f}')
print({k: len(v) for k, v in per_edge.items()}, 'distinct stars with a dip within 0.5 d of that edge')

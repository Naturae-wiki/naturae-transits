# Question B, finer: dip rate per window relative to the share of data in it.
from lib import *
rows = json.load(open('dip_times.json'))
T0, _, _ = load_clean(24265684, 1)
segs = json.load(open('sector1_events.json'))['segments']
wins = {}
for i, (a, b) in enumerate(segs):
    for x in [0.25, 0.5, 1.0]:
        wins[f'orbit{i+1} start +{x}'] = (a, a + x)
        wins[f'orbit{i+1} end -{x}'] = (b - x, b)
wins['jitter 1347.70-1349.35'] = (1347.70, 1349.35)
print(f"{'window':28s} data_share  dips(all)  stars  dips(not matching)  rate ratio")
for k, (a, b) in wins.items():
    sh = np.mean((T0 >= a) & (T0 <= b))
    sel = [r for r in rows if a <= r['t'] <= b]
    nm = [r for r in sel if not r['match']]
    print(f"{k:28s} {sh:9.3f}  {len(sel):9d}  {len(set(r['tic'] for r in sel)):5d}  {len(nm):18d}  {len(sel)/len(rows)/sh:9.1f}")
# union of all orbit edges at 0.5 d plus jitter
for x in [0.25, 0.5, 1.0]:
    def inw(tt):
        m = np.zeros_like(np.atleast_1d(tt), bool)
        for a, b in segs:
            m |= ((tt >= a) & (tt <= a + x)) | ((tt >= b - x) & (tt <= b))
        return m
    sh = inw(T0).mean(); tt = np.array([r['t'] for r in rows]); m = inw(tt)
    nm = np.array([not r['match'] for r in rows])
    jit = (tt >= 1347.70) & (tt <= 1349.35); shj = sh + np.mean((T0 >= 1347.70) & (T0 <= 1349.35))
    print(f'all four orbit edges +-{x} d: data {sh:.3f}, dips {m.sum()}/83 (not matching {(m & nm).sum()}/50);'
          f' with jitter window: data {shj:.3f}, dips {(m | jit).sum()}/83 (not matching {((m | jit) & nm).sum()}/50)')

# Effect of flooring the noise factor at 1 on the noise-aware periodic search (base variant).
import json, sys
sys.path.insert(0, '/Users/marchica/Progetti/naturae-transits/validation/diagnosis/scripts')
import numpy as np
from lib import quiet, planets, inject
HK = {3: 1, 4: 4 / 3, 6: 2, 9: 3, 12: 4, 18: 6}
V = json.load(open('var_base.json'))
TR = inject()['trials']
st = {(r['tic'], r['sector']): r for r in V if r['kind'] == 'star'}; tr = {r['i']: r for r in V if r['kind'] == 'trial'}
allF = []
for r in V:
    allF += [v for v in r['F'].values()]
allF = np.array(allF)
print('F over all runs: min %.2f  p5 %.2f  median %.2f  frac<1 %.3f' % (allF.min(), np.percentile(allF, 5), np.median(allF), (allF < 1).mean()))
def Fof(r, m): 
    F = r['F']; h = HK[int(m)]
    k = min(F, key=lambda k: abs(float(k) - h)); return F[k]
def peak(r, floor):
    best = None
    for m, b in r['per_dur'].items():
        F = Fof(r, m); F = max(F, 1.0) if floor else F
        s = b['snr'] / F
        if best is None or s > best[0]: best = (s, b['period'], b['t0'], b['duration'])
    return best
for floor in (False, True):
    same = sum(abs(peak(r, floor)[1] - r['peak_na']['period']) < 1e-9 for r in V)
    for thr in (7.1,):
        q = sum(peak(st[(c['tic'], 1)], floor)[0] >= thr for c in quiet())
        pl = sum(1 for s in planets() if (p := peak(st[(s['tic'], s['sector'])], floor))[0] >= thr and abs(p[1] - s['period_days']) / s['period_days'] <= 0.01)
        inj = sum(1 for i, x in enumerate(TR) if x['kind'] == 'periodic' and x['depth_ppm'] in (500.0, 1000.0) and (p := peak(tr[i], floor))[0] >= thr and abs(p[1] - x['period_days']) / x['period_days'] <= 0.01)
        sp = sum(peak(tr[i], floor)[0] >= thr for i, x in enumerate(TR) if x['kind'] == 'single')
        print(f'floor={floor} thr={thr} (no two-event rule; same peak as stored in {same}/{len(V)}): quiet {q}/41 planets {pl}/100 inj {inj}/160 single->periodic {sp}/60')

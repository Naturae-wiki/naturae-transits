# Per-star noise table for the 41 quiet candidates, with their engine outcome.
from lib import *
N = json.load(open('noise.json'))
print(f"{'tic':>9} {'tmag':>5} {'verdict':>8} {'ndip':>4} {'P':>6} {'snr':>5} {'durh':>4} | r_pt  F1h  F3h  F6h  b1 b3 b6 | snr/F(dur)")
rows = []
for c in quiet():
    r = N[f"{c['tic']}_1"]; p = c['periodic']
    s = ''
    if p:
        dh = p['duration_days'] * 24
        h = min(r['F_slide'], key=lambda k: abs(float(k) - dh))
        s = f"{p['snr'] / r['F_slide'][h]:.1f}"
    print(f"{c['tic']:>9} {c['tmag']:5.2f} {c['verdict'][:8]:>8} {len(c['dips']):>4} "
          f"{(p['period_days'] if p else 0):6.2f} {(p['snr'] if p else 0):5.1f} {(p['duration_days']*24 if p else 0):4.1f} | "
          f"{r['r_pt']:.2f} {r['F_slide']['1']:.2f} {r['F_slide']['3']:.2f} {r['F_slide']['6']:.2f} "
          f"{r['beta']['1']:.2f} {r['beta']['3']:.2f} {r['beta']['6']:.2f} | {s}")
for grp in ['selected', 'periodic_signal']:
    v = [N[f"{c['tic']}_1"] for c in quiet() if c['verdict'] == grp]
    for h in ['1', '3', '6']:
        a = np.array([x['F_slide'][h] for x in v])
        print(grp, h, 'F_slide median %.2f range %.2f-%.2f' % (np.median(a), a.min(), a.max()))
    a = np.array([x['r_pt'] for x in v]); print(grp, 'r_pt median %.2f range %.2f-%.2f' % (np.median(a), a.min(), a.max()))

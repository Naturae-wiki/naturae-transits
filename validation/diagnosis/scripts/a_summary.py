# Question A: false alarms grouped by the star's measured noise factor.
from lib import *
N = json.load(open('noise.json'))
rows = []
for c in quiet():
    r = N[f"{c['tic']}_1"]
    rows.append((r['F_slide']['3'], r['r_pt'], bool(c['periodic']), len(c['dips']), sum(not d['matches_periodic'] for d in c['dips'])))
rows = np.array(rows, float)
for lo, hi in [(0, 1.2), (1.2, 1.7), (1.7, 3), (3, 100)]:
    s = (rows[:, 0] >= lo) & (rows[:, 0] < hi)
    print(f'F(3h) in [{lo},{hi}): stars {s.sum():2d}, with periodic {int(rows[s,2].sum()):2d}, dips {int(rows[s,3].sum()):3d}, dips not matching {int(rows[s,4].sum()):3d}')
P = [N[f"{s['tic']}_{s['sector']}"] for s in planets()]
f3 = np.array([p['F_slide']['3'] for p in P])
print('planet hosts F(3h): <1.2 %d, 1.2-1.7 %d, 1.7-3 %d, >=3 %d' % ((f3 < 1.2).sum(), ((f3 >= 1.2) & (f3 < 1.7)).sum(), ((f3 >= 1.7) & (f3 < 3)).sum(), (f3 >= 3).sum()))
# fraction of 3-h windows reaching snr >= 8 on the 20 stars without signal vs the 21 with
for grp in ['selected', 'periodic_signal']:
    v = [N[f"{c['tic']}_1"]['tail8']['3'] for c in quiet() if c['verdict'] == grp]
    print(grp, 'share of 3-h windows with dip snr >= 8 (signal masked): median %.2e max %.2e' % (np.median(v), np.max(v)))

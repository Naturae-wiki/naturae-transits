# Per-event depths of the flagged planets: is the scatter from partial coverage, gaps, or edges?
from lib import *
import oe
R = json.load(open('e_planets.json'))
cov_dev = []
for r in R:
    s = [x for x in planets() if x['tic'] == r['tic']][0]; g = s['signal']
    t, f, e = load_clean(s['tic'], s['sector'])
    ev = oe.per_event(t, f, e, g['period_days'], g['t0_btjd'], g['duration_days'])
    exp_n = g['duration_days'] / (2 / 1440)
    d = np.array([x['depth'] for x in ev]); er = np.array([x['err'] for x in ev]); n = np.array([x['n'] for x in ev])
    m = np.median(d)
    for x in ev:
        cov_dev.append((r['flagged'], x['n'] / exp_n, (x['depth'] - m) / m, (x['depth'] - m) / x['err'], dist_to_gap(t, x['centre'])))
    if r['flagged']:
        print(r['tic'], 'snr %.0f' % r['snr'], ' '.join(f"[{x['epoch']%2}:{x['depth']*1e6:.0f}±{x['err']*1e6:.0f} c{x['n']/exp_n:.2f} g{dist_to_gap(t, x['centre']):.2f}]" for x in ev))
cd = np.array(cov_dev, dtype=float)
for lab, sel in [('flagged', cd[:, 0] == 1), ('unflagged', cd[:, 0] == 0)]:
    full = sel & (cd[:, 1] >= 0.95); part = sel & (cd[:, 1] < 0.95)
    print(lab, 'events', sel.sum(), ' |dev|/median depth: full-coverage median %.3f (n=%d), partial median %.3f (n=%d);  |dev|/err full %.1f partial %.1f' %
          (np.median(np.abs(cd[full, 2])), full.sum(), np.median(np.abs(cd[part, 2])) if part.any() else np.nan, part.sum(),
           np.median(np.abs(cd[full, 3])), np.median(np.abs(cd[part, 3])) if part.any() else np.nan))

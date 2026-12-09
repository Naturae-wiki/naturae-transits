# Question E: for each flagged planet, which single event drives the odd/even difference, and where it sits.
from lib import *
import oe
cnt = {}
for s in planets():
    g = s['signal']
    if not g or s['classification'] != 'recovered' or 'OddEvenMismatch' not in g['flags']: continue
    t, f, e = load_clean(s['tic'], s['sector'])
    P, t0, D = g['period_days'], g['t0_btjd'], g['duration_days']
    ev = oe.per_event(t, f, e, P, t0, D, min_pts=1)
    exp_n = D / (2 / 1440)
    base = oe.parity_stats(ev)['sig_white']
    loo = []
    for i in range(len(ev)):
        st = oe.parity_stats(ev[:i] + ev[i + 1:])
        loo.append(st.get('sig_white', 0) if st else 0)
    i = int(np.argmin(loo)); x = ev[i]
    segs = segments(t)
    de = min(min(abs(x['centre'] - a), abs(x['centre'] - b)) for a, b in segs)
    dg = dist_to_gap(t, x['centre'])
    med = np.median([y['depth'] for y in ev])
    cov = x['n'] / exp_n
    where = ('partial coverage' if cov < 0.9 else 'within 0.3 d of a gap' if dg < 0.3 else 'within 1 d of orbit edge' if de < 1 else 'mid-orbit')
    cnt.setdefault(where, []).append(s['tic'])
    print(f"{s['tic']:>9} sig {base:5.1f} -> {min(loo):4.1f} without event at {x['centre']:.2f} (cover {cov:.2f}, gap {dg:.2f} d, orbit edge {de:.2f} d, depth {x['depth']/med:.2f} x median); next-best LOO {sorted(loo)[1] if len(loo)>1 else np.nan:.1f}")
print({k: len(v) for k, v in cnt.items()})

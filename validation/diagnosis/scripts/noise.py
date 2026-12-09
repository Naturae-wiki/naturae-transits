# Question A: per-point flux_err vs actual scatter vs binned (red) scatter, per star.
# Output: noise.json  {key: {...}}
from lib import *
DURS_H = [1, 4/3, 2, 3, 4, 6, 8]
out = {}
stars = [(c['tic'], c['sector'], c['periodic'], 'quiet') for c in quiet()]
stars += [(s['tic'], s['sector'], s['signal'], 'planet') for s in planets()]
for tic, sec, sig, kind in stars:
    t, f, e = load_clean(tic, sec)
    keep = np.ones(len(t), bool)
    if sig:
        keep &= ~in_transit(t, sig['period_days'], sig['t0_btjd'], sig['duration_days'], 1.5)
        keep &= ~in_transit(t, sig['period_days'], sig['t0_btjd'] + sig['period_days'] / 2, sig['duration_days'], 1.5)
    tm, fm, em = t[keep], f[keep], e[keep]
    s_pt = robust_std(fm - 1)
    rec = dict(tic=tic, sector=sec, kind=kind, n=len(t), s_pt=s_pt, med_err=float(np.median(em)),
               r_pt=s_pt / np.median(em), F_bin={}, beta={}, F_slide={}, tail8={})
    for h in DURS_H:
        D = h / 24
        b = binned(tm, fm, em, D)
        z = b[:, 0] / b[:, 1]
        rec['F_bin'][h] = robust_std(z)
        nb = np.median(b[:, 3])
        rec['beta'][h] = robust_std(b[:, 2]) / (s_pt / np.sqrt(nb))
        _, _, snr, _ = box_series(tm, fm, em, D)
        rec['F_slide'][h] = robust_std(snr)
        rec['tail8'][h] = float(np.nanmean(snr >= 8))
    out[f'{tic}_{sec}'] = rec
json.dump(out, open('noise.json', 'w'), indent=1)

def summ(kind, fn):
    v = np.array([fn(r) for r in out.values() if r['kind'] == kind])
    return f"median {np.median(v):.2f}  IQR {np.percentile(v,25):.2f}-{np.percentile(v,75):.2f}  range {v.min():.2f}-{v.max():.2f}"
for kind in ['quiet', 'planet']:
    print(f'== {kind}')
    print(' point scatter / median flux_err :', summ(kind, lambda r: r['r_pt']))
    for h in [1, 3, 6]:
        print(f' {h} h beta (binned / white from point scatter):', summ(kind, lambda r: r['beta'][h]))
        print(f' {h} h F_bin (binned / engine err)          :', summ(kind, lambda r: r['F_bin'][h]))
        print(f' {h} h F_slide (robust std of dip snr)      :', summ(kind, lambda r: r['F_slide'][h]))

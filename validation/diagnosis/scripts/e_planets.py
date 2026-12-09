# Question E on the 93 recovered planets: where does the odd/even difference come from?
from lib import *
import oe
N = json.load(open('noise.json'))
KEYS = ['1', '1.3333333333333333', '2', '3', '4', '6', '8']
def Fkey(rec, dur): return rec['F_slide'][min(KEYS, key=lambda k: abs(float(k) - dur * 24))]

def t14(t, f, P, t0, depth):
    """Full duration from the phase-folded 5-min binned curve: span where depth > 25 % of the box depth."""
    ph = ((t - t0 + P / 2) % P) - P / 2
    k = np.abs(ph) < 0.5
    b = np.round(ph[k] / (5 / 1440)).astype(int)
    u = np.unique(b)
    prof = np.array([1 - np.median(f[k][b == x]) for x in u]) - (1 - np.median(f))
    x = u * 5 / 1440
    inside = x[prof > 0.25 * depth]
    # contiguous run around 0
    if len(inside) == 0: return np.nan
    c = inside[np.argmin(np.abs(inside))]
    lo = hi = c
    s = set(np.round(inside / (5 / 1440)).astype(int))
    i = int(round(c / (5 / 1440)))
    j = i
    while j + 1 in s: j += 1
    while i - 1 in s: i -= 1
    return (j - i + 1) * 5 / 1440

rows = []
for s in planets():
    if s['classification'] != 'recovered': continue
    g = s['signal']; tic, sec = s['tic'], s['sector']
    t, f, e = load_clean(tic, sec)
    P, t0, D = g['period_days'], g['t0_btjd'], g['duration_days']
    ev = oe.per_event(t, f, e, P, t0, D)
    base = oe.parity_stats(ev)
    T14 = t14(t, f, P, t0, g['depth'])
    cen = oe.fit_centres(t, f, e, P, t0, D)
    ev_al = oe.per_event(t, f, e, P, t0, D, centres=cen)
    al = oe.parity_stats(ev_al)
    ev_loc = oe.per_event(t, f, e, P, t0, D, local=True)
    loc = oe.parity_stats(ev_loc)
    ev_al_loc = oe.per_event(t, f, e, P, t0, D, centres=cen, local=True)
    alloc = oe.parity_stats(ev_al_loc)
    # box widened to T14 (if longer) centred on fitted centres
    Dw = max(D, T14) if np.isfinite(T14) else D
    ev_w = oe.per_event(t, f, e, P, t0, Dw, centres=cen)
    wide = oe.parity_stats(ev_w)
    # timing residuals of fitted centres vs linear ephemeris (minutes)
    ks = np.array(sorted(cen)); cs = np.array([cen[k] for k in ks])
    okk = (cs > t[0]) & (cs < t[-1])
    ttv = (cs[okk] - (t0 + ks[okk] * P)) * 1440
    rows.append(dict(tic=tic, snr=g['snr'], P=P, P_cat=s['period_days'], dur_h=D * 24, T14_h=T14 * 24,
                     n_tr=g['n_transits'], flagged='OddEvenMismatch' in g['flags'],
                     sig_engine=g['odd_even_sigma'], rel_engine=(abs(g["odd_depth"] - g["even_depth"]) / (0.5 * (g["odd_depth"] + g["even_depth"])) if g["odd_depth"] + g["even_depth"] > 0 else None),
                     base=base, aligned=al, local=loc, aligned_local=alloc, wide=wide,
                     F=Fkey(N[f'{tic}_{sec}'], D), ttv_rms=float(np.sqrt(np.mean(ttv**2))) if len(ttv) else np.nan,
                     ttv_span=float(np.ptp(ttv)) if len(ttv) else np.nan,
                     drift_min=float(abs(P - s['period_days']) * (t[-1] - t[0]) / P * 1440)))
def conv(o):
    if isinstance(o, dict): return {k: conv(v) for k, v in o.items()}
    if isinstance(o, list): return [conv(v) for v in o]
    if isinstance(o, (np.floating,)): return float(o)
    if isinstance(o, (np.integer, np.bool_)): return o.item()
    return o
json.dump(conv(rows), open('e_planets.json', 'w'), indent=1)
print('n', len(rows))

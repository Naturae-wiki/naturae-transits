"""Options experiment: re-run the Python replica of the engine (clean -> BLS -> dips) under
pipeline variants, on the 41 quiet stars, the 100 planet stars and a subset of the injections.

  ./py variants.py <name> <window_days> <edge_mask_days>

edge_mask_days: after cleaning, drop points closer than this to the start or end of each
segment (segments split at gaps > 0.5 d, i.e. the TESS orbits).
Per run it stores: the white peak, the per-duration bests, the noise factors F(D) measured on the
run's own curve (whole curve, no signal mask), per-event stats of the white and noise-aware peaks,
and the dips (white and noise-aware)."""
import sys, json
from multiprocessing import Pool
from lib import *
import blspy, engine_py
from validate_inject import trapezoid_periodic, trapezoid_single

NAME, WINDOW, EDGE = sys.argv[1], float(sys.argv[2]), float(sys.argv[3])
HK = {3: 1, 4: 4 / 3, 6: 2, 9: 3, 12: 4, 18: 6}


def edge_mask(t, x):
    if x <= 0:
        return np.ones(len(t), bool)
    keep = np.ones(len(t), bool)
    for a, b in segments(t, 0.5):
        keep &= ~(((t >= a) & (t < a + x)) | ((t <= b) & (t > b - x)))
    return keep


def run_curve(t, f, e):
    peak, per, _ = blspy.search(t, f, e)
    F = {h: robust_std(box_series(t, f, e, h / 24)[2]) for h in sorted(set(list(HK.values()) + engine_py.SINGLE_H))}
    na = max(per.values(), key=lambda b: b['snr'] / F[HK[b['m']]])
    na = dict(na, snr_na=na['snr'] / F[HK[na['m']]])
    out = dict(peak=peak, per_dur={str(m): v for m, v in per.items()}, F={str(k): v for k, v in F.items()},
               peak_na=na,
               events=engine_py.events(t, f, e, peak['period'], peak['t0'], peak['duration']),
               events_na=engine_py.events(t, f, e, na['period'], na['t0'], na['duration']),
               dips=engine_py.dips(t, f, e), dips_na=engine_py.dips(t, f, e, F=F),
               n=len(t), t_first=float(t[0]), t_last=float(t[-1]))
    return out


def prep(raw_t, raw_f, raw_e, raw_q):
    t, f, e, _ = clean_py(raw_t, raw_f, raw_e, raw_q, window=WINDOW)
    k = edge_mask(t, EDGE)
    return t[k], f[k], e[k]


def job(j):
    kind, a = j
    if kind == 'star':
        tic, sec = a
        r = load_raw(tic, sec)
        res = run_curve(*prep(r['time'], r['flux'], r['err'], r['quality']))
        res.update(kind='star', tic=tic, sector=sec)
        return res
    x = TRIALS[a]
    r = load_raw(x['tic'], 1)
    f = r['flux'].copy()
    if x['kind'] == 'periodic':
        f *= trapezoid_periodic(r['time'], x['period_days'], x['t_inj'], x['duration_days'], x['depth_ppm'] * 1e-6)
    else:
        f *= trapezoid_single(r['time'], x['t_inj'], x['duration_days'], x['depth_ppm'] * 1e-6)
    res = run_curve(*prep(r['time'], f, r['err'], r['quality']))
    res.update(kind='trial', i=a, tic=x['tic'])
    return res


def conv(o):
    if isinstance(o, dict): return {str(k): conv(v) for k, v in o.items()}
    if isinstance(o, list): return [conv(v) for v in o]
    if isinstance(o, np.floating): return float(o)
    if isinstance(o, (np.integer, np.bool_)): return o.item()
    return o


TRIALS = inject()['trials']
if __name__ == '__main__':
    jobs = [('star', (c['tic'], 1)) for c in quiet()] + [('star', (s['tic'], s['sector'])) for s in planets()]
    jobs += [('trial', i) for i, x in enumerate(TRIALS)
             if (x['kind'] == 'periodic' and x['depth_ppm'] in (500.0, 1000.0)) or x['kind'] == 'single']
    res = []
    with Pool(10) as pool:
        for k, v in enumerate(pool.imap_unordered(job, jobs)):
            res.append(v)
            print(k, flush=True)
    json.dump(conv(res), open(f'var_{NAME}.json', 'w'))
    print('done')

# Question E: candidate odd/even rules on four populations.
#   planets  : 93 recovered known planets (should not flag)
#   inj      : recovered injected periodic transits, identical at every epoch (should not flag)
#   quiet    : the 21 periodic signals on quiet-looking stars (unlabelled)
#   eb       : synthetic eclipsing binaries injected into the 20 quiet stars: two eclipses per
#              EB period with depth ratio r, found by the Python BLS replica (should flag)
import sys
from multiprocessing import Pool
from lib import *
import oe, blspy
from validate_inject import trapezoid_periodic, trap

TR = inject()['trials']
QSEL = [x['tic'] for x in inject()['clean']]


def F_at(t, f, e, dur):
    return robust_std(box_series(t, f, e, dur)[2])


def stats(t, f, e, P, t0, dur):
    return oe.candidate_stats(t, f, e, P, t0, dur, F_at(t, f, e, dur))


EB_CFG = [(ph, dp, r) for ph in (2.0, 5.0) for dp in (3000.0, 10000.0) for r in (0.5, 0.8, 0.9)]


def job(j):
    kind, a = j
    if kind == 'planet':
        s = a; g = s['signal']
        t, f, e = load_clean(s['tic'], s['sector'])
        return dict(kind=kind, tic=s['tic'], snr=g['snr'], **stats(t, f, e, g['period_days'], g['t0_btjd'], g['duration_days']))
    if kind == 'quiet':
        c = a; g = c['periodic']
        t, f, e = load_clean(c['tic'], 1)
        return dict(kind=kind, tic=c['tic'], snr=g['snr'], P=g['period_days'], **stats(t, f, e, g['period_days'], g['t0_btjd'], g['duration_days']))
    if kind == 'inj':
        x = TR[a]; g = x['run']['signal']
        r = load_raw(x['tic'], 1)
        fl = r['flux'] * trapezoid_periodic(r['time'], x['period_days'], x['t_inj'], x['duration_days'], x['depth_ppm'] * 1e-6)
        t, f, e, _ = clean_py(r['time'], fl, r['err'], r['quality'])
        return dict(kind=kind, i=a, snr=g['snr'], depth_ppm=x['depth_ppm'], P=x['period_days'],
                    **stats(t, f, e, g['period_days'], g['t0_btjd'], g['duration_days']))
    if kind == 'eb':
        tic, (ph, dp, rr) = a
        r = load_raw(tic, 1)
        rng = np.random.default_rng(tic % 100000 + int(ph * 10) + int(dp) + int(rr * 100))
        Peb = 2 * ph; dur = 0.1 * Peb ** (1 / 3)
        t0 = np.nanmin(r['time'][r['quality'] == 0]) + rng.uniform() * Peb
        m = trapezoid_periodic(r['time'], Peb, t0, dur, dp * 1e-6) * trapezoid_periodic(r['time'], Peb, t0 + ph, dur, rr * dp * 1e-6)
        t, f, e, _ = clean_py(r['time'], r['flux'] * m, r['err'], r['quality'])
        peak, _, _ = blspy.search(t, f, e)
        found = 'half' if abs(peak['period'] - ph) / ph < 0.01 else ('full' if abs(peak['period'] - Peb) / Peb < 0.01 else 'other')
        st = stats(t, f, e, peak['period'], peak['t0'], peak['duration']) if found == 'half' else {}
        return dict(kind=kind, tic=tic, P_half=ph, depth=dp, ratio=rr, found=found, snr=peak['snr'], **st)


def conv(o):
    if isinstance(o, dict): return {str(k): conv(v) for k, v in o.items()}
    if isinstance(o, list): return [conv(v) for v in o]
    if isinstance(o, np.floating): return float(o)
    if isinstance(o, (np.integer, np.bool_)): return o.item()
    return o


if __name__ == '__main__':
    jobs = [('planet', s) for s in planets() if s['classification'] == 'recovered']
    jobs += [('quiet', c) for c in quiet() if c['periodic']]
    jobs += [('inj', i) for i, x in enumerate(TR) if x['kind'] == 'periodic' and x['recovered']]
    jobs += [('eb', (tic, cfg)) for tic in QSEL for cfg in EB_CFG]
    res = []
    with Pool(10) as pool:
        for k, v in enumerate(pool.imap_unordered(job, jobs)):
            res.append(v); print(k, flush=True)
    json.dump(conv(res), open('e_rules.json', 'w'))
    print('done')

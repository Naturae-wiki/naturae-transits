"""Features for the candidate binary rules (validation/diagnosis/binaries-0.4).

For every periodic signal reported by engine 0.4 (var-30 run, final defaults) on
already-used data -- binaries.csv (50), recovered planets A/B/C, field s1/s14/s27,
recovered periodic injections (Whole-MaskedBoth, quiet A/B/C) -- computes, on the
cleaned curve (engine `dump`; injections: raw PDCSAP x trapezoid, cleaned by the
Python copy of prepare.rs) and on the pre-detrending curve:

  sec_any_k   best white box snr at any phase whose centre is >= k durations from
              the primary centre (k = 1.5, 2, 3), divided by vetting_noise_factor;
              boxes holding < 50 % of the median box weight are skipped
  r2, r3      depth of a box of 2x / 3x the duration on the same centres, over the
              depth of the engine box (recomputed)
  mod_*       phase-locked modulation of the pre-detrending curve: out-of-eclipse
              points (|phase| >= d/P and |phase-0.5| >= d/P) folded at P into 10 bins,
              weighted means per bin for each orbit (split at the largest gap) and
              pooled; mod_amp = max-min of pooled bins, mod_corr = Pearson
              correlation of the two orbits' bin means

Output: /tmp/bin04/features.json. Run: ./py b04_features.py [--jobs N]
"""
import json, sys, os
import numpy as np
from multiprocessing import Pool
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from b04_lib import *

C04 = '/tmp/choice-0.4'
FILES = json.load(open(C04 + '/files.json'))
PATH = {}
for k, v in FILES.items():
    for tic, sec, p in v:
        assert int(sec) != 40
        PATH[(int(tic), int(sec))] = p


def raw_from_fits(path):
    from astropy.io import fits
    assert '-s0040-' not in path
    with fits.open(path) as h:
        d = h[1].data
        t = np.array(d['TIME'], float)
        f = np.array(d['PDCSAP_FLUX'], float)
        e = np.array(d['PDCSAP_FLUX_ERR'], float)
        q = np.array(d['QUALITY'], int)
    return t, f, e, q


def sliding_median(t, f, window):
    half = window / 2
    lo = np.searchsorted(t, t - half, 'left')
    hi = np.searchsorted(t, t + half, 'right')
    return np.array([np.median(f[a:b]) for a, b in zip(lo, hi)])


def clean_py(t, f, e, q, window=1.0, clip=5.0):
    """prepare::clean_sector in numpy (checked against `dump` in earlier work)."""
    ok = (q == 0) & np.isfinite(t) & np.isfinite(f) & np.isfinite(e) & (e > 0)
    t, f, e = t[ok], f[ok], e[ok]
    o = np.argsort(t, kind='stable')
    t, f, e = t[o], f[o], e[o]
    m = np.median(f)
    f, e = f / m, e / m
    raw = (t.copy(), f.copy(), e.copy())
    tr = sliding_median(t, f, window)
    f, e = f / tr, e / tr
    sig = 1.4826 * np.median(np.abs(f - 1))
    k = f <= 1 + clip * sig
    return (t[k], f[k], e[k]), raw


def trap(dt, dur, depth):
    half = dur / 2; ramp = dur / 10; a = np.abs(dt)
    return np.where(a >= half, 1.0, np.where(a <= half - ramp, 1 - depth, 1 - depth * (half - a) / ramp))


def inj_model(t, P, t0, dur, depth):
    ph = np.mod(t - t0, P)
    m = trap(np.minimum(ph, P - ph), dur, depth)
    return np.where(np.isfinite(t), m, 1.0)


def sec_any(t, f, e, P, t0, d, Fv, ks=(1.5, 2.0, 3.0)):
    g, dep, err, snr = phase_scan(t, f, e, P, t0, d)
    W = 1 / err**2
    W = np.where(np.isfinite(W), W, 0)
    ok = W >= 0.5 * np.median(W[W > 0]) if np.any(W > 0) else W > 0
    dist = np.minimum(g, 1 - g) * P / d          # centre distance in durations
    out = {}
    # leave-one-epoch-out version: at every phase, the smallest snr over the
    # removal of each single epoch (a lone dip cannot make the secondary)
    w = 1 / e**2
    y = f - np.median(f)
    ph = ((t - t0) / P) % 1.0
    hw = d / P / 2
    loo = np.full(len(g), -np.inf)
    for j, c in enumerate(g):
        dist_c = min(c, 1 - c) * P / d
        if not ok[j] or dist_c < ks[1]:
            continue
        x = (ph - c + 0.5) % 1.0 - 0.5
        k = np.abs(x) < hw
        ep = np.floor((t[k] - t0) / P - c + 0.5).astype(int)
        ep -= ep.min() if k.any() else 0
        We = np.bincount(ep, w[k]); He = np.bincount(ep, (w * y)[k])
        Wt, Ht = We.sum(), He.sum()
        r = Wt - We
        with np.errstate(divide='ignore', invalid='ignore'):
            s = np.where(r > 0, -(Ht - He) / np.sqrt(r), np.inf)
        loo[j] = s.min() if len(s) > 1 else -np.inf
    i = int(np.argmax(loo))
    out['sec_any_loo'] = float(loo[i] / Fv) if np.isfinite(loo[i]) else 0.0
    out['sec_any_loo_phase'] = float(g[i])
    for k in ks:
        s = np.where(ok & (dist >= k) & np.isfinite(snr), snr, -np.inf)
        i = int(np.argmax(s))
        out[f'sec_any_{k}'] = float(s[i] / Fv) if np.isfinite(s[i]) else 0.0
        out[f'sec_any_{k}_phase'] = float(g[i])
        out[f'sec_any_{k}_depth'] = float(dep[i])
    return out


def modulation(tr, fr, er, P, t0, d, nb=10):
    w = 1 / er**2
    ph = ((tr - t0) / P) % 1
    pd = np.minimum(ph, 1 - ph)
    keep = (pd >= d / P) & (np.abs(ph - 0.5) >= d / P)
    # split at the largest gap (two TESS orbits)
    j = int(np.argmax(np.diff(tr)))
    half = np.arange(len(tr)) > j
    b = np.minimum((ph * nb).astype(int), nb - 1)
    res = {}
    means = []
    for sel in (keep, keep & ~half, keep & half):
        W = np.bincount(b[sel], w[sel], nb)
        H = np.bincount(b[sel], (w * fr)[sel], nb)
        with np.errstate(invalid='ignore', divide='ignore'):
            means.append(H / W)
    pooled, a, c = means
    res['mod_amp'] = float(np.nanmax(pooled) - np.nanmin(pooled)) if np.all(np.isfinite(pooled)) else float('nan')
    ok = np.isfinite(a) & np.isfinite(c)
    if ok.sum() >= 6:
        x, y = a[ok] - a[ok].mean(), c[ok] - c[ok].mean()
        den = np.sqrt((x * x).sum() * (y * y).sum())
        res['mod_corr'] = float((x * y).sum() / den) if den > 0 else 0.0
        res['mod_amp_min_orbit'] = float(min(np.ptp(a[ok]), np.ptp(c[ok])))
    else:
        res['mod_corr'] = float('nan'); res['mod_amp_min_orbit'] = float('nan')
    res['n_cycles_orbit'] = float(min(tr[j] - tr[0], tr[-1] - tr[j + 1]) / P)
    return res


def features(item):
    key, sig, src = item
    try:
        P, t0, d = sig['period_days'], sig['t0_btjd'], sig['duration_days']
        Fv = sig['vetting_noise_factor']
        if src[0] == 'dump':
            tic, sec = src[1], src[2]
            tc, fc, ec = load_clean(tic, sec)
            t, f, e, q = raw_from_fits(src[3])
            ok = (q == 0) & np.isfinite(t) & np.isfinite(f) & np.isfinite(e) & (e > 0)
            tr, fr, er = t[ok], f[ok], e[ok]
            o = np.argsort(tr, kind='stable'); tr, fr, er = tr[o], fr[o], er[o]
            m = np.median(fr); fr, er = fr / m, er / m
        else:  # injection
            _, path, Pi, ti, di, depi = src
            t, f, e, q = raw_from_fits(path)
            f = f * inj_model(t, Pi, ti, di, depi)
            (tc, fc, ec), (tr, fr, er) = clean_py(t, f, e, q)
        out = dict(key=key)
        dd, de = box_stats(tc, fc, ec, P, t0, d)
        out['depth_re'] = float(dd)
        for k in (2, 3):
            dk, _ = box_stats(tc, fc, ec, P, t0, k * d)
            out[f'r{k}'] = float(dk / dd) if dd > 0 else float('nan')
        out.update(sec_any(tc, fc, ec, P, t0, d, Fv))
        s5, e5 = box_stats(tc, fc, ec, P, t0 + P / 2, d)
        out['sec_half_re'] = float(s5 / e5 / Fv)
        out.update(modulation(tr, fr, er, P, t0, d))
        return out
    except Exception as ex:  # noqa
        return dict(key=key, error=repr(ex))


def items():
    v = V30
    its = []
    meta = {}
    b = json.load(open(v + '/binaries.json'))
    for s in b['stars']:
        if s['signal']:
            k = f"bin:{s['tic']}"
            its.append((k, s['signal'], ('dump', s['tic'], s['sector'], PATH[(s['tic'], s['sector'])])))
            meta[k] = dict(set='binaries', tic=s['tic'], sector=s['sector'], P_ref=s['period_days'],
                           cls=s['classification'], signal=s['signal'], nonplanet=s['non_planet_at_period'])
    for name, lab in [('planets', 'A'), ('planets-b', 'B'), ('planets-c', 'C')]:
        d = json.load(open(f'{v}/{name}.json'))
        for s in d['stars']:
            if s['classification'] != 'recovered':
                continue
            k = f"pl{lab}:{s['tic']}"
            its.append((k, s['signal'], ('dump', s['tic'], s['sector'], PATH[(s['tic'], s['sector'])])))
            meta[k] = dict(set='planets' + lab, tic=s['tic'], sector=s['sector'], P_ref=s['period_days'],
                           signal=s['signal'], depth_ppm=s.get('depth_ppm'))
    labels = {}
    for s in ('field-s14', 'field-s27'):
        L = json.load(open(f'{R}/validation/diagnosis/{s}/labels.json'))
        labels[s] = {x['tic']: x['label'] for x in L['periodic']}
    for s, key in [('field-s1', 's1'), ('field-s14', 'field-s14.csv'), ('field-s27', 'field-s27.csv')]:
        for tic, sec, path in FILES[key]:
            rp = f'{v}/{s}/{tic}.json'
            if not os.path.exists(rp):
                continue
            r = json.load(open(rp))
            for sig in r['periodic']:
                k = f'{s}:{tic}'
                its.append((k, sig, ('dump', tic, sec, path)))
                meta[k] = dict(set=s, tic=tic, sector=sec, signal=sig,
                               label=labels.get(s, {}).get(tic, 'new' if s != 'field-s1' else 'unlabelled'))
    qpath = {}
    for key in ('quiet.csv', 'quiet-b.csv', 'quiet-c.csv'):
        for tic, sec, path in FILES[key]:
            qpath[(tic, sec)] = path
    for name in ('inject', 'inject-b', 'inject-c'):
        d = json.load(open(f'{C04}/Whole-MaskedBoth/{name}.json'))
        for i, t in enumerate(d['trials']):
            if t['kind'] != 'periodic' or not t['recovered']:
                continue
            k = f"{name}:{t['tic']}:{t['index']}"
            sig = t['run']['signal']
            its.append((k, sig, ('inj', qpath[(t['tic'], t['sector'])], t['period_days'], t['t_inj'],
                                 t['duration_days'], t['depth_ppm'] * 1e-6)))
            meta[k] = dict(set=name, tic=t['tic'], sector=t['sector'], signal=sig,
                           depth_ppm=t['depth_ppm'], P_inj=t['period_days'])
    return its, meta


if __name__ == '__main__':
    jobs = int(sys.argv[sys.argv.index('--jobs') + 1]) if '--jobs' in sys.argv else 8
    its, meta = items()
    print(len(its), 'signals', flush=True)
    # warm the dump cache serially-safe: dumps are written per file, distinct names
    with Pool(jobs) as p:
        res = p.map(features, its, chunksize=4)
    out = {}
    for r in res:
        k = r.pop('key')
        out[k] = dict(meta[k], **r)
    json.dump(out, open(WORK + '/features.json', 'w'), indent=0, default=float)
    print('errors', sum('error' in r for r in out.values()))

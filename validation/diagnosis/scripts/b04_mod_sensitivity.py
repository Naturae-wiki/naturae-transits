"""Sensitivity of rule R4 (phase-locked modulation) to the number of phase bins.
Recomputes only the modulation statistics (pre-detrending curve) for every signal
with 8, 10 and 12 bins and counts R4 hits (cycles >= 2, corr >= 0.8,
amp >= 0.5 depth) on unflagged signals. Run: ./py b04_mod_sensitivity.py"""
import json, sys, os
import numpy as np
from multiprocessing import Pool
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from b04_features import items, raw_from_fits, inj_model, modulation

BF = {'OddEvenMismatch', 'SecondaryEclipse', 'VShaped', 'TooDeep'}


def one(it):
    key, sig, src = it
    path = src[3] if src[0] == 'dump' else src[1]
    t, f, e, q = raw_from_fits(path)
    if src[0] == 'inj':
        f = f * inj_model(t, src[2], src[3], src[4], src[5])
    ok = (q == 0) & np.isfinite(t) & np.isfinite(f) & np.isfinite(e) & (e > 0)
    t, f, e = t[ok], f[ok], e[ok]
    o = np.argsort(t, kind='stable'); t, f, e = t[o], f[o], e[o]
    m = np.median(f); f, e = f / m, e / m
    out = {}
    for nb in (8, 10, 12):
        r = modulation(t, f, e, sig['period_days'], sig['t0_btjd'], sig['duration_days'], nb=nb)
        hit = (r['n_cycles_orbit'] >= 2 and r['mod_corr'] >= 0.8 and np.isfinite(r['mod_amp'])
               and r['mod_amp'] >= 0.5 * sig['depth'])
        out[nb] = (bool(hit), r['mod_corr'])
    return key, out


if __name__ == '__main__':
    its, meta = items()
    with Pool(8) as p:
        res = dict(p.map(one, its, chunksize=8))
    for nb in (8, 10, 12):
        c = {}
        for k, r in res.items():
            m = meta[k]
            if set(m['signal']['flags']) & BF or not r[nb][0]:
                continue
            s = m['set']
            if s == 'binaries' and m['cls'] != 'matched_not_flagged':
                continue
            c.setdefault(s, []).append(m['tic'])
        print(f'bins {nb}:', {k: (len(v), sorted(v)) for k, v in sorted(c.items())})

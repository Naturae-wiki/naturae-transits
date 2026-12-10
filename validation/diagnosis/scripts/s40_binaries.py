# Binaries B, "right period, no flag": out-of-eclipse modulation at P and P/2 (reflection, ellipsoidal) and
# the level at phase 0.5, on the raw PDCSAP curve and on the cleaned curve. Run: ./py s40_binaries.py
import json
import numpy as np
from s40_lib import *
B = results('binaries-b'); out = {}
for tic in (10048801, 11561667, 13349647, 13840107, 14091704, 14614418):
    s = B[tic]; g = s['signal']; P, t0, dur = g['period_days'], g['t0_btjd'], g['duration_days']
    L = load(tic, s['sector']); r = L['r']; ok = L['ok']
    res = {}
    for nm, t, f in [('raw', r['TIME'][ok], r['PDCSAP_FLUX'][ok] / L['norm']), ('clean', L['t'], L['f'])]:
        ph = ((t - t0) / P) % 1
        oot = (np.minimum(ph, 1 - ph) * P > 1.5 * dur) & (np.abs(ph - 0.5) * P > 1.5 * dur)
        x = 2 * np.pi * ph[oot]
        A = np.c_[np.ones(oot.sum()), np.cos(x), np.sin(x), np.cos(2 * x), np.sin(2 * x)]
        c, *_ = np.linalg.lstsq(A, f[oot], rcond=None)
        err = mad(f[oot] - A @ c) / np.sqrt(oot.sum() / 2)
        sec = np.abs(ph - 0.5) * P < dur / 2
        res[nm] = dict(reflection_cos1_ppm=round(-c[1] * 1e6), ellipsoidal_cos2_ppm=round(-c[3] * 1e6), sin1_ppm=round(c[2] * 1e6), sin2_ppm=round(c[4] * 1e6),
                       coef_err_ppm=round(err * 1e6, 1), phase05_minus_oot_ppm=round((np.mean(f[sec]) - np.median(f[oot])) * 1e6), phase05_err_ppm=round(mad(f[oot]) / np.sqrt(sec.sum()) * 1e6))
    out[tic] = dict(P=P, depth_ppm=round(g['depth'] * 1e6), dur_h=round(dur * 24, 2), shape_ratio=round(g['shape_ratio'], 2), odd_even_sigma=round(g['odd_even_sigma'], 2),
                    secondary_snr=round(g['secondary_snr'], 1), secondary_anywhere=(round(g['secondary_anywhere_snr'], 1), round(g['secondary_anywhere_phase'], 2)),
                    phase_locked_corr=g['phase_locked_corr'], noise_factor=round(s['noise_factor'], 2), tmag=r['hdr'].get('TESSMAG'), teff=r['hdr'].get('TEFF'), radius=r['hdr'].get('RADIUS'), **res)
    print(tic, out[tic])
json.dump(out, open(f'{OUT}/binaries_b_modulation.json', 'w'), indent=1, default=float)

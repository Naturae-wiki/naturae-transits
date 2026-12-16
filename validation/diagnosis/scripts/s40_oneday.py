# Is the 0.9997-d signal of TIC 10363353 shared by other sector-40 field stars (instrumental) or its own?
# Folds every analysed field-s40 star at the reported ephemeris and measures the box depth and the
# amplitude of a 1/P sinusoid, grouped by camera/CCD. Run: ./py s40_oneday.py
import json
import numpy as np
import matplotlib; matplotlib.use('Agg')
import matplotlib.pyplot as plt
from s40_lib import *

F = results('field-s40'); p = F[10363353]['periodic']
P, t0, dur = p['period_days'], p['t0_btjd'], p['duration_days']
rows = []
for tic, s in F.items():
    if s['status'] != 'analysed': continue
    L = load(tic, 40); t, f = L['t'], L['f']; h = L['r']['hdr']
    ph = ((t - t0) / P + 0.5) % 1 - 0.5; k = np.abs(ph * P) < dur / 2
    sd = mad(f); dep = np.median(f) - np.mean(f[k]); err = sd / np.sqrt(k.sum())
    # least-squares 1/P sinusoid amplitude
    A = np.c_[np.ones_like(t), np.sin(2 * np.pi * (t - t0) / P), np.cos(2 * np.pi * (t - t0) / P)]
    c = np.linalg.lstsq(A, f, rcond=None)[0]
    rows.append(dict(tic=tic, cam=h.get('CAMERA'), ccd=h.get('CCD'), teff=h.get('TEFF'), rad=h.get('RADIUS'), tmag=s['tmag'], nf=s['noise_factor'],
                     depth_ppm=dep * 1e6, depth_sig=dep / err, amp_ppm=float(np.hypot(c[1], c[2]) * 1e6), cos_ppm=float(c[2] * 1e6), sin_ppm=float(c[1] * 1e6),
                     reported=bool(s['periodic'] or s['dips'] or s['variable'])))
me = [r for r in rows if r['tic'] == 10363353][0]
print('target', me)
same = [r for r in rows if (r['cam'], r['ccd']) == (me['cam'], me['ccd']) and r['tic'] != 10363353]
quiet = [r for r in rows if not r['reported']]
for nm, g in [('same CCD', same), ('all unreported', quiet)]:
    d = np.array([r['depth_ppm'] for r in g]); sg = np.array([r['depth_sig'] for r in g])
    print(nm, 'n', len(g), 'median depth ppm', round(float(np.median(d)), 1), 'n with depth_sig>3', int((sg > 3).sum()), 'n with depth_sig<-3', int((sg < -3).sum()),
          'median 1/P amp ppm', round(float(np.median([r['amp_ppm'] for r in g])), 1))
# vector mean of the 1/P sinusoid per CCD (a shared systematic would add coherently)
for key in sorted({(r['cam'], r['ccd']) for r in rows}):
    g = [r for r in rows if (r['cam'], r['ccd']) == key and r['nf'] < 50 and r['tic'] != 10363353]
    vc = np.mean([r['cos_ppm'] for r in g]); vs = np.mean([r['sin_ppm'] for r in g])
    print('camera/ccd', key, 'n', len(g), 'vector-mean 1/P amplitude ppm', round(float(np.hypot(vc, vs)), 1), 'cos', round(float(vc), 1), 'sin', round(float(vs), 1),
          'median single-star amplitude', round(float(np.median([r['amp_ppm'] for r in g])), 1))
rank = sorted(rows, key=lambda r: -r['depth_sig'])[:8]
for r in rank: print('top', r)
json.dump(dict(P=P, t0=t0, dur=dur, target=me, rows=rows), open(f'{OUT}/oneday_check.json', 'w'), indent=1, default=float)
fig, ax = plt.subplots(1, 2, figsize=(13, 5))
for g, col, lab in [(rows, '0.6', 'all field-s40'), (same, 'b', f"same camera {me['cam']} CCD {me['ccd']}"), ([me], 'r', 'TIC 10363353')]:
    ax[0].plot([r['nf'] for r in g], [r['depth_sig'] for r in g], 'o', color=col, ms=4, label=lab)
    ax[1].plot([r['tmag'] for r in g], [r['depth_ppm'] for r in g], 'o', color=col, ms=4, label=lab)
ax[0].set_xscale('log'); ax[0].set_xlabel('sector noise factor'); ax[0].set_ylabel('box depth / white error at the 10363353 ephemeris'); ax[0].axhline(0, color='k', lw=.5); ax[0].legend(fontsize=8)
ax[1].set_xlabel('Tmag'); ax[1].set_ylabel('box depth (ppm)'); ax[1].set_ylim(-400, 400); ax[1].axhline(0, color='k', lw=.5)
fig.suptitle(f'All sector-40 field stars folded at P={P:.5f} d, t0={t0:.4f}, box {dur*24:.1f} h'); fig.tight_layout()
fig.savefig(f'{OUT}/oneday_check.png', dpi=70)

# Background: every star's SAP_BKG (in units of its own median SAP flux) carries a 1/P component with the
# same phase; a star whose cleaned flux follows the high-passed background has a background leak.
def hp(T, y, w=1.0):
    lo = np.searchsorted(T, T - w / 2); hi = np.searchsorted(T, T + w / 2, 'right')
    return y - np.array([np.median(y[a:b]) for a, b in zip(lo, hi)])
bk_rows = []
for r in rows:
    L = load(r['tic'], 40); q = L['r']; ok = L['ok']; T = q['TIME'][ok]
    sap = np.nanmedian(q['SAP_FLUX'][ok]); bk = q['SAP_BKG'][ok] / sap
    A = np.c_[np.ones_like(T), np.sin(2 * np.pi * (T - t0) / P), np.cos(2 * np.pi * (T - t0) / P)]
    cb = np.linalg.lstsq(A, bk, rcond=None)[0]
    b = np.interp(L['t'], T, hp(T, bk))
    bk_rows.append(dict(tic=r['tic'], bkg_amp_ppm=float(np.hypot(cb[1], cb[2]) * 1e6), bkg_phase_deg=float(np.degrees(np.arctan2(cb[1], cb[2]))),
                        flux_phase_deg=float(np.degrees(np.arctan2(r['sin_ppm'], r['cos_ppm']))), flux_on_bkg_coef=float(np.polyfit(b, L['f'] - 1, 1)[0])))
ph = np.array([x['bkg_phase_deg'] for x in bk_rows]); co = np.array([x['flux_on_bkg_coef'] for x in bk_rows])
tb = [x for x in bk_rows if x['tic'] == 10363353][0]
print('background 1/P phase over all stars: median', round(float(np.median(ph)), 1), 'range', round(float(ph.min()), 1), round(float(ph.max()), 1))
print('target', tb)
print('flux-on-background coefficient: median', round(float(np.median(co)), 4), '; stars with coef > 0.1:', [(x['tic'], round(x['flux_on_bkg_coef'], 3)) for x in bk_rows if x['flux_on_bkg_coef'] > 0.1])
json.dump(dict(P=P, t0=t0, dur=dur, target=me, rows=rows, background=bk_rows), open(f'{OUT}/oneday_check.json', 'w'), indent=1, default=float)

L = load(10363353, 40); q = L['r']; ok = L['ok']; T = q['TIME'][ok]
bk = hp(T, q['SAP_BKG'][ok] / np.nanmedian(q['SAP_FLUX'][ok]))
fig, ax = plt.subplots(3, 1, figsize=(12, 10))
phf = phase(L['t'], P, t0); c, m = binned(phf, L['f'] - 1, -.25, .75, 60)
ax[0].plot(c, m * 1e6, 'o-r', ms=3, label='cleaned flux TIC 10363353 (ppm)')
phb = phase(T, P, t0); cb_, mb = binned(phb, bk, -.25, .75, 60)
ax[0].plot(cb_, 0.22 * mb * 1e6, 's-g', ms=3, label='0.22 x high-passed SAP_BKG / star flux (ppm)'); ax[0].legend(fontsize=8); ax[0].set_xlabel('phase at P=%.5f d' % P)
ax[1].plot(L['t'], (L['f'] - 1) * 1e6, ',k'); tb_, bb = binned(L['t'], np.interp(L['t'], T, bk) * 0.22 * 1e6, L['t'].min(), L['t'].max(), 600)
tf_, fb = binned(L['t'], (L['f'] - 1) * 1e6, L['t'].min(), L['t'].max(), 600)
ax[1].plot(tf_, fb, '-r', lw=.8, label='cleaned flux, 1-h bins'); ax[1].plot(tb_, bb, '-g', lw=.8, label='0.22 x background'); ax[1].set_ylim(-600, 400); ax[1].legend(fontsize=8)
ax[2].plot(T, q['SAP_BKG'][ok], ',g'); ax[2].set_ylabel('SAP_BKG (e/s)'); ax[2].set_xlabel('BTJD')
fig.suptitle('TIC 10363353: the 1-d signal follows the sector-40 background pattern'); fig.tight_layout(); fig.savefig(f'{OUT}/oneday_10363353_background.png', dpi=65)

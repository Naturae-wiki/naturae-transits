# TIC 372264750 (planets D): what is the dip near phase 0.35 found by the secondary-anywhere test? Run: ./py s40_phase035.py
import numpy as np
import matplotlib; matplotlib.use('Agg')
import matplotlib.pyplot as plt
from s40_lib import *
s = results('planets-d')[372264750]; g = s['signal']; P, t0 = g['period_days'], g['t0_btjd']
L = load(372264750, s['sector']); t, f = L['t'], L['f']
ph = phase(t, P, t0)
c, m = binned(ph, f, -.25, .75, 400)
k = (c > 0.2) & (c < 0.5); i = np.nanargmin(np.where(k, m, np.nan)); pc = c[i]
print('min between phase 0.2 and 0.5 at', round(pc, 4), 'depth ppm', round((1 - m[i]) * 1e6))
# width and depth from a finer box scan around that phase
best = None
for w in np.arange(0.5, 4.01, 0.25) / 24:
    for p0 in np.linspace(pc - 0.03, pc + 0.03, 61):
        kk = np.abs((ph - p0) * P) < w / 2; d = np.median(f) - f[kk].mean(); e = mad(f) / np.sqrt(kk.sum())
        if best is None or d / e > best[0]: best = (d / e, d, p0, w)
print('box: snr %.1f depth %.0f ppm phase %.4f width %.2f h' % (best[0], best[1] * 1e6, best[2], best[3] * 24))
ps, w = best[2], best[3]
ep = t0 + (np.arange(-1, 20) + ps) * P; ep = [x for x in ep if np.sum(np.abs(t - x) < w / 2) > 0.5 * w / (2 / 1440)]
fig, ax = plt.subplots(2, max(len(ep), 1), figsize=(2.6 * len(ep), 6), squeeze=False)
per = []
for j, x in enumerate(ep):
    mm = np.abs(t - x) < 0.3; cc, bb = binned(t[mm] - x, f[mm], -0.3, 0.3, 24)
    ax[0, j].plot((t[mm] - x) * 24, f[mm], '.', color='0.7', ms=1); ax[0, j].plot(cc * 24, bb, 'o-r', ms=2)
    ax[0, j].axvspan(-w / 2 * 24, w / 2 * 24, color='b', alpha=.1); ax[0, j].set_ylim(0.997, 1.002); ax[0, j].set_title(f'{x:.2f}', fontsize=8)
    kk = np.abs(t - x) < w / 2; per.append((round(x, 2), round((np.median(f) - f[kk].mean()) * 1e6)))
ax[1, 0].plot(per and [p[0] for p in per], [p[1] for p in per], 'o-'); ax[1, 0].set_ylabel('depth ppm')
for j in range(1, len(ep)): ax[1, j].axis('off')
print('per-event depth (ppm):', per, 'white error per event ~', round(mad(f) / np.sqrt(w / (2 / 1440)) * 1e6))
fig.suptitle(f'TIC 372264750: events at phase {ps:.3f} of P={P:.5f} d, box {w*24:.2f} h'); fig.tight_layout()
fig.savefig(f'{OUT}/planet_372264750_phase035.png', dpi=65)

# Zoom panels around single dips (raw PDCSAP, SAP, cleaned, BKG). Run: ../scripts/py zoom.py
import numpy as np, matplotlib; matplotlib.use('Agg'); import matplotlib.pyplot as plt
from plots import load, binned, OUT
for tic, tc, w in [(29260474, 2041.184, 1.0), (2372796, 2059.96, 1.5), (30110465, 2037.108, 1.0), (30110465, 2057.836, 1.0)]:
    L = load(tic); r = L['r']; ok = L['ok']; t = r['TIME']; m = ok & (np.abs(t - tc) < w)
    fig, ax = plt.subplots(4, 1, figsize=(12, 9), sharex=True)
    ax[0].plot(t[m], r['PDCSAP_FLUX'][m] / L['norm'], '.k', ms=1); ax[0].set_ylabel('PDCSAP')
    ax[1].plot(t[m], r['SAP_FLUX'][m] / np.nanmedian(r['SAP_FLUX'][ok]), '.k', ms=1); ax[1].set_ylabel('SAP')
    mc = np.abs(L['t'] - tc) < w; ax[2].plot(L['t'][mc], L['f'][mc], '.k', ms=1)
    cc, mm = binned(L['t'][mc], L['f'][mc], tc - w, tc + w, 50); ax[2].plot(cc, mm, 'o-r', ms=3); ax[2].set_ylabel('cleaned')
    ax[3].plot(t[m], r['SAP_BKG'][m], '.g', ms=1); ax[3].set_ylabel('BKG')
    for x in ax: x.axvline(tc, color='m', lw=.6)
    fig.suptitle(f'TIC {tic} zoom around {tc}'); fig.tight_layout(); fig.savefig(f'{OUT}/zoom_{tic}_{tc:.0f}.png', dpi=65); plt.close(fig)

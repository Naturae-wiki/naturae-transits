# Question C: raw, trend and cleaned curves of the worst stars, with the reported dips.
import matplotlib; matplotlib.use('Agg')
import matplotlib.pyplot as plt
from lib import *
q = quiet()
rank = sorted([c for c in q if c['dips']], key=lambda c: (-sum(not d['matches_periodic'] for d in c['dips']), -len(c['dips'])))
print([(c['tic'], len(c['dips']), sum(not d['matches_periodic'] for d in c['dips'])) for c in rank[:8]])
for c in rank[:8]:
    tic = c['tic']; r = load_raw(tic, 1)
    t, f, e, tr = clean_py(r['time'], r['flux'], r['err'], r['quality'])
    ok = (r['quality'] == 0) & np.isfinite(r['flux'])
    norm = np.median(r['flux'][ok])
    fig, ax = plt.subplots(3, 1, figsize=(16, 10), sharex=True)
    ax[0].plot(r['time'][ok], r['flux'][ok] / norm, ',k'); ax[0].plot(t, tr, '-r', lw=1)
    sap = r['sap'][ok]; ax[0].plot(r['time'][ok], sap / np.median(sap) - 0.0 , ',', color='0.6')
    ax[0].set_title(f'TIC {tic}: PDCSAP/median (black), SAP (grey), 1-d sliding median (red)')
    ax[1].plot(t, f, ',k')
    # 2-h binned
    b = np.floor((t - t[0]) / (1 / 24)); 
    ub = np.unique(b); bt = [t[b == u].mean() for u in ub]; bf = [f[b == u].mean() for u in ub]
    ax[1].plot(bt, bf, '.b', ms=2)
    s = robust_std(f - 1); ax[1].set_ylim(1 - 8 * s, 1 + 6 * s)
    ax[2].plot(r['time'], r['bkg'] / np.nanmedian(r['bkg'][ok]), ',g'); ax[2].set_ylabel('SAP_BKG / median')
    for d in c['dips']:
        for a in ax[:2]:
            a.axvspan(d['t0_btjd'] - d['duration_days'] / 2, d['t0_btjd'] + d['duration_days'] / 2,
                      color='orange' if d['matches_periodic'] else 'magenta', alpha=0.3)
        ax[1].text(d['t0_btjd'], 1 - 7 * s, f"{d['snr']:.0f}", ha='center')
    p = c['periodic']
    if p:
        k = np.arange(-1, 60); cen = p['t0_btjd'] + k * p['period_days']
        for x in cen[(cen > t[0] - 1) & (cen < t[-1] + 1)]:
            ax[1].axvline(x, color='c', lw=0.5)
        ax[1].set_title(f"cleaned; periodic P={p['period_days']:.3f} d (cyan), dips magenta (not matching) / orange (matching), snr labelled")
    fig.tight_layout(); fig.savefig(f'plots/worst_{tic}.png', dpi=70); plt.close(fig)

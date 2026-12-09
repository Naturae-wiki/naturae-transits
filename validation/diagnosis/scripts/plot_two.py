# Question F: curves of the two planets that lost the slot, with the winning box and the planet's transits.
import matplotlib; matplotlib.use('Agg'); import matplotlib.pyplot as plt
from lib import *
for s in planets():
    if s['tic'] not in (9989136, 17385917): continue
    r = load_raw(s['tic'], s['sector']); t, f, e, tr = clean_py(r['time'], r['flux'], r['err'], r['quality'])
    ok = (r['quality'] == 0) & np.isfinite(r['flux'])
    g = s['signal']
    fig, ax = plt.subplots(2, 1, figsize=(16, 7), sharex=True)
    ax[0].plot(r['time'][ok], r['flux'][ok] / np.median(r['flux'][ok]), ',k'); ax[0].plot(t, tr, 'r-', lw=1)
    ax[1].plot(t, f, ',k')
    b = np.floor((t - t[0]) / (1 / 24)); u = np.unique(b)
    ax[1].plot([t[b == x].mean() for x in u], [f[b == x].mean() for x in u], '.b', ms=3)
    for k in range(-2, 12):
        x = g['t0_btjd'] + k * g['period_days']; ax[1].axvspan(x - g['duration_days'] / 2, x + g['duration_days'] / 2, color='m', alpha=0.3)
    # catalogue planet: find its epoch from the per-duration best box at the catalogue period
    import blspy
    _, per, _ = blspy.search(t, f, e)
    hit = [v for v in per.values() if abs(v['period'] - s['period_days']) / s['period_days'] < 0.01]
    if hit:
        h = hit[0]
        for k in range(-2, 12):
            ax[1].axvline(h['t0'] + k * h['period'], color='g', lw=1)
    sd = robust_std(f - 1); ax[1].set_ylim(1 - 10 * sd, 1 + 6 * sd)
    ax[0].set_title(f"TIC {s['tic']} s{s['sector']}: winning box P={g['period_days']:.3f} (magenta), planet P={s['period_days']:.3f} (green lines)")
    fig.tight_layout(); fig.savefig(f"plots/lost_{s['tic']}.png", dpi=70)

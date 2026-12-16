# Plots for the by-eye classification of the engine 0.5 held-out run. Run from this folder: ./py s40_plots.py
# Writes validation/diagnosis/field-s40/*.png and prints the numbers quoted in labels.
import sys
import numpy as np
import matplotlib; matplotlib.use('Agg')
import matplotlib.pyplot as plt
from s40_lib import *


def periodic_fig(tic, sector, P, t0, dur, depth, flags, title, out, cat_P=None):
    L = load(tic, sector); r, ok, t, f = L['r'], L['ok'], L['t'], L['f']
    sd = mad(f)
    fig = plt.figure(figsize=(18, 13)); gs = fig.add_gridspec(4, 4)
    a = fig.add_subplot(gs[0, :]); b = fig.add_subplot(gs[1, :], sharex=a)
    rawf = r['PDCSAP_FLUX'][ok] / L['norm']; rawt = r['TIME'][ok]
    a.plot(rawt, rawf, ',k'); a.set_ylabel('PDCSAP / median')
    b.plot(t, f, ',k'); b.set_ylabel('cleaned (nt-0.5 dump)')
    ep = t0 + np.arange(-3000, 3000) * P; ep = ep[(ep > t.min() - 0.1) & (ep < t.max() + 0.1)]
    if len(ep) <= 60:
        for x in ep: a.axvline(x, color='r', lw=.5, alpha=.5); b.axvline(x, color='r', lw=.5, alpha=.5)
    for s0, s1 in segments(t):
        for x in (a, b): x.axvspan(s0, s0 + .5, color='c', alpha=.15, lw=0); x.axvspan(s1 - .5, s1, color='c', alpha=.15, lw=0)
    lo = min(np.percentile(f, .05) - sd, 1 - 6 * sd); b.set_ylim(lo, 1 + max(5 * sd, 0.2 * (1 - lo)))
    # row 3: folds of the cleaned curve
    w = min(max(3 * dur, 0.15), P / 4)
    for k, (off, nm) in enumerate([(0.0, 'phase 0 (box)'), (0.5, 'phase 0.5')]):
        ax = fig.add_subplot(gs[2, k])
        ph = (((t - t0) / P - off + 0.5) % 1 - 0.5) * P; m = np.abs(ph) < w
        ax.plot(ph[m] * 24, f[m], '.', color='0.75', ms=1.5)
        c, mm = binned(ph[m], f[m], -w, w, 60); ax.plot(c * 24, mm, 'o-r', ms=2.5, lw=.8)
        if off == 0 and depth is not None:
            ax.plot(np.array([-w, -dur / 2, -dur / 2, dur / 2, dur / 2, w]) * 24, 1 - depth * np.array([0, 0, 1, 1, 0, 0]), 'b-', lw=1)
        ax.set_title(f'P={P:.5f} d, {nm}', fontsize=9); ax.set_xlabel('hours from phase')
        ax.set_ylim(np.nanmin(mm) - 3 * sd / np.sqrt(max(1, m.sum() / 60)) - 2 * sd, np.nanmax(mm) + 2 * sd)
    for k, (PP, nm) in enumerate([(2 * P, '2P'), (P / 2, 'P/2')]):
        ax = fig.add_subplot(gs[2, 2 + k])
        ph = phase(t, PP, t0); ax.plot(ph, f, '.', color='0.75', ms=1)
        c, mm = binned(ph, f, -0.25, 0.75, 200); ax.plot(c, mm, '-r', lw=1)
        ax.set_title(f'fold at {nm} = {PP:.5f} d (cleaned)', fontsize=9); ax.set_xlabel('phase')
        ax.set_ylim(np.nanmin(mm) - 2 * sd, np.nanmax(mm) + 2 * sd)
    # row 4: raw curve fold, odd/even, periodogram
    ax = fig.add_subplot(gs[3, 0]); ph = phase(rawt, P, t0)
    ax.plot(ph, rawf, '.', color='0.75', ms=1); c, mm = binned(ph, rawf, -0.25, 0.75, 200); ax.plot(c, mm, '-r', lw=1)
    rs = mad(rawf); ax.set_ylim(np.nanmin(mm) - 3 * rs, np.nanmax(mm) + 3 * rs); ax.set_title('raw PDCSAP folded at P', fontsize=9)
    ax = fig.add_subplot(gs[3, 1]); n = np.round((t - t0) / P).astype(int)
    for par, col in [(0, 'b'), (1, 'm')]:
        mk = (n % 2 == par); ph = ((t[mk] - t0) / P + 0.5) % 1 - 0.5; m = np.abs(ph * P) < w
        c, mm = binned(ph[m] * P * 24, f[mk][m], -w * 24, w * 24, 40); ax.plot(c, mm, 'o-', color=col, ms=2, label='even' if par == 0 else 'odd')
    ax.legend(fontsize=8); ax.set_title('odd / even epochs at P (cleaned)', fontsize=9)
    ax = fig.add_subplot(gs[3, 2:])
    fr, pw = lomb(rawt, rawf); ax.plot(fr, pw, 'k', lw=.6, label='raw')
    fr2, pw2 = lomb(t, f); ax.plot(fr2, pw2, 'g', lw=.6, alpha=.7, label='cleaned')
    for x in (1 / P, 2 / P, 0.5 / P): ax.axvline(x, color='r', lw=.5, ls=':')
    if cat_P: ax.axvline(1 / cat_P, color='b', lw=.5, ls='--')
    ax.set_xscale('log'); ax.set_xlabel('frequency (1/d)'); ax.legend(fontsize=8)
    pk = fr[np.argmax(pw)]; pk2 = fr2[np.argmax(pw2)]
    ax.set_title(f'Lomb-Scargle: raw peak {pk:.3f} c/d (P={1/pk:.3f} d), cleaned peak {pk2:.3f} c/d', fontsize=9)
    fig.suptitle(f'{title}  flags={flags}', fontsize=10)
    fig.tight_layout(); fig.savefig(f'{OUT}/{out}.png', dpi=65); plt.close(fig)
    return dict(raw_ls_peak_d=1 / pk, clean_ls_peak_d=1 / pk2, raw_mad=rs, clean_mad=sd, n_epochs_in_data=len(epochs_in_data(t, P, t0, dur)))


def dips_fig(tic, dips, P=None, t0=None):
    L = load(tic, 40); r, ok, t, f = L['r'], L['ok'], L['t'], L['f']
    T = r['TIME']; fin = np.isfinite(T)
    fig, ax = plt.subplots(5, 1, figsize=(16, 12), sharex=True)
    ax[0].plot(T[ok], r['PDCSAP_FLUX'][ok] / L['norm'], ',k'); ax[0].set_ylabel('PDCSAP/med')
    ax[1].plot(T[ok], r['SAP_FLUX'][ok] / np.nanmedian(r['SAP_FLUX'][ok]), ',k'); ax[1].set_ylabel('SAP/med')
    sd = mad(f); ax[2].plot(t, f, ',k'); ax[2].set_ylim(min(np.percentile(f, .05) - sd, 1 - 6 * sd), 1 + 5 * sd); ax[2].set_ylabel('cleaned')
    ax[3].plot(T[ok], r['SAP_BKG'][ok] / np.nanmedian(r['SAP_BKG'][ok]), ',g'); ax[3].set_ylabel('SAP_BKG/med')
    q = r['Q']; nz = fin & (q != 0)
    ax[4].plot(T[nz], np.log2(q[nz] & -q[nz]), '|r', ms=8); ax[4].set_ylabel('lowest quality bit')
    for d in dips:
        for x in ax: x.axvspan(d['t0_btjd'] - d['duration_days'] / 2, d['t0_btjd'] + d['duration_days'] / 2, color='orange' if d['matches_periodic'] else 'magenta', alpha=.4)
    fig.suptitle(f'TIC {tic}: {len(dips)} dips (orange = matches periodic, magenta = other)', fontsize=10)
    fig.tight_layout(); fig.savefig(f'{OUT}/dips_{tic}.png', dpi=65); plt.close(fig)


def zoom_fig(tic, tc, w=1.0):
    L = load(tic, 40); r, ok = L['r'], L['ok']; T = r['TIME']; m = ok & (np.abs(T - tc) < w)
    allm = np.isfinite(T) & (np.abs(T - tc) < w)
    fig, ax = plt.subplots(5, 1, figsize=(12, 11), sharex=True)
    ax[0].plot(T[m], r['PDCSAP_FLUX'][m] / L['norm'], '.k', ms=1); ax[0].set_ylabel('PDCSAP')
    ax[1].plot(T[m], r['SAP_FLUX'][m] / np.nanmedian(r['SAP_FLUX'][ok]), '.k', ms=1); ax[1].set_ylabel('SAP')
    mc = np.abs(L['t'] - tc) < w; ax[2].plot(L['t'][mc], L['f'][mc], '.k', ms=1)
    c, mm = binned(L['t'][mc], L['f'][mc], tc - w, tc + w, 60); ax[2].plot(c, mm, 'o-r', ms=2.5); ax[2].set_ylabel('cleaned')
    ax[3].plot(T[m], r['SAP_BKG'][m], '.g', ms=1); ax[3].set_ylabel('SAP_BKG')
    q = r['Q']; nz = allm & (q != 0)
    for b in range(16):
        k = nz & ((q >> b) & 1 == 1)
        if k.any(): ax[4].plot(T[k], np.full(k.sum(), b), '|', ms=8, label=f'bit {b} ({1 << b})')
    ax[4].set_ylabel('quality bit'); ax[4].legend(fontsize=7, ncol=4)
    for x in ax: x.axvline(tc, color='m', lw=.6)
    fig.suptitle(f'TIC {tic} zoom around {tc:.3f}'); fig.tight_layout(); fig.savefig(f'{OUT}/zoom_{tic}_{tc:.2f}.png', dpi=65); plt.close(fig)
    return {int(1 << b): [round(float(x), 3) for x in T[nz & ((q >> b) & 1 == 1)][[0, -1]]] for b in range(16) if (nz & ((q >> b) & 1 == 1)).any()}


def epoch_fig(tic, sector, P, t0, dur, cat_depth):
    """One panel per epoch of the best box at the catalogue period, +-0.6 d, cleaned curve with 30-min bins."""
    L = load(tic, sector); t, f = L['t'], L['f']; sd = mad(f)
    ep = t0 + np.arange(int(np.floor((t.min() - t0) / P)), int(np.ceil((t.max() - t0) / P)) + 1) * P
    ep = [x for x in ep if np.any(np.abs(t - x) < 0.6)]
    fig, ax = plt.subplots(1, len(ep), figsize=(4 * len(ep), 4), squeeze=False); ax = ax[0]
    for a, x in zip(ax, ep):
        m = np.abs(t - x) < 0.6; a.plot((t[m] - x) * 24, f[m], '.', color='0.7', ms=1.5)
        c, mm = binned(t[m] - x, f[m], -0.6, 0.6, 58); a.plot(c * 24, mm, 'o-r', ms=2.5)
        a.axvspan(-dur / 2 * 24, dur / 2 * 24, color='b', alpha=.1); a.axhline(1 - cat_depth, color='b', lw=.6, ls='--')
        a.set_title(f'{x:.3f}  ({m.sum()} pts)', fontsize=9); a.set_ylim(1 - max(2.5 * cat_depth, 4 * sd), 1 + 3 * sd); a.set_xlabel('hours')
    fig.suptitle(f'TIC {tic}: epochs of the best box at catalogue P={P:.4f} d (blue band = box, dashed = catalogue depth)', fontsize=10)
    fig.tight_layout(); fig.savefig(f'{OUT}/planet_{tic}_epochs.png', dpi=65); plt.close(fig)


if __name__ == '__main__':
    os.makedirs(OUT, exist_ok=True)
    info = {}
    what = sys.argv[1:] or ['field', 'planets', 'binaries']
    if 'field' in what:
        F = results('field-s40')
        for tic, s in F.items():
            p = s['periodic']
            if p:
                info[f'periodic_{tic}'] = periodic_fig(tic, 40, p['period_days'], p['t0_btjd'], p['duration_days'], p['depth'], p['flags'],
                    f"field s40 TIC {tic} Tmag {s['tmag']:.2f} P={p['period_days']:.5f} depth={p['depth']:.5f} snr={p['snr']:.1f} F={p['noise_factor']:.1f} n={p['n_transits']}", f'periodic_{tic}')
            v = s['variable']
            if v:
                info[f'variable_{tic}'] = periodic_fig(tic, 40, v['period_days'], 2390.7, 0.1, None, [],
                    f"field s40 TIC {tic} Tmag {s['tmag']:.2f} variable label P={v['period_days']:.4f} amp={v['amplitude']:.5f} n_events={v['n_events']} star F={s['noise_factor']:.1f}", f'variable_{tic}')
            if s['dips']:
                dips_fig(tic, s['dips'])
                for d in s['dips']:
                    if not d['matches_periodic']:
                        info[f"zoom_{tic}_{d['t0_btjd']:.2f}"] = zoom_fig(tic, d['t0_btjd'])
    if 'planets' in what:
        Pd = results('planets-d')
        for tic in (306955329, 358516596, 381856447, 354619337, 372264750):
            s = Pd[tic]; g = s['signal']
            info[f'planet_{tic}'] = periodic_fig(tic, s['sector'], g['period_days'], g['t0_btjd'], g['duration_days'], g['depth'], g['flags'],
                f"planets D TIC {tic} s{s['sector']} cat P={s['period_days']:.4f} cat depth={s['depth_ppm']:.0f} ppm | engine P={g['period_days']:.4f} depth={g['depth']*1e6:.0f} ppm snr={g['snr']:.1f} F={g['noise_factor']:.1f} n={g['n_transits']} sec_snr={g['secondary_snr']:.1f} sec_any={g['secondary_anywhere_snr']:.1f}@{g['secondary_anywhere_phase']:.2f} shape={g['shape_ratio']:.2f}", f'planet_{tic}', cat_P=s['period_days'])
        for tic in (296739893, 363548415, 366411016, 388811663):
            s = Pd[tic]; L = load(tic, s['sector'])
            # mask the first 0.3 d of each orbit (ramps) for the scan only
            keep = np.ones(len(L['t']), bool)
            for a0, _ in segments(L['t']): keep &= ~((L['t'] >= a0) & (L['t'] < a0 + 0.3))
            dep, t0, dur, snr = box_scan(L['t'][keep], L['f'][keep], s['period_days'], durs=(1 / 24, 1.5 / 24, 2 / 24, 3 / 24, 4 / 24, 6 / 24))
            ep = epochs_in_data(L['t'], s['period_days'], t0, dur)
            # spread of the number of covered epochs over all possible epochs (catalogue epoch unknown locally)
            ns = [len(epochs_in_data(L['t'], s['period_days'], L['t'].min() + x * s['period_days'], 3 / 24)) for x in np.linspace(0, 1, 50, endpoint=False)]
            info[f'planet_{tic}'] = dict(best_box_depth_ppm=dep * 1e6, best_t0=t0, best_dur_h=dur * 24, best_box_snr=snr, epochs_at_best=[round(x, 3) for x in ep], n_epochs_min_max=(min(ns), max(ns)), baseline=L['t'].max() - L['t'].min(),
                                       segments=[(round(a, 2), round(b, 2)) for a, b in segments(L['t'])])
            epoch_fig(tic, s['sector'], s['period_days'], t0, dur, s['depth_ppm'] * 1e-6)
            info[f'planet_{tic}'].update(periodic_fig(tic, s['sector'], s['period_days'], t0, dur, s['depth_ppm'] * 1e-6, ['not recovered'],
                f"planets D TIC {tic} s{s['sector']} NOT recovered; cat P={s['period_days']:.4f} depth={s['depth_ppm']:.0f} ppm F={s['noise_factor']:.2f}; best box at cat P: t0={t0:.3f} dur={dur*24:.0f} h depth={dep*1e6:.0f} ppm rough snr={snr:.1f}; blue box = catalogue depth", f'planet_{tic}', cat_P=s['period_days']))
    if 'binaries' in what:
        B = results('binaries-b')
        for tic in (10048801, 11561667, 13349647, 13840107, 14091704, 14614418):
            s = B[tic]; g = s['signal']
            info[f'binary_{tic}'] = periodic_fig(tic, s['sector'], g['period_days'], g['t0_btjd'], g['duration_days'], g['depth'], g['flags'],
                f"binaries B TIC {tic} s{s['sector']} cat P={s['period_days']:.4f} | engine P={g['period_days']:.4f} depth={g['depth']*1e6:.0f} ppm snr={g['snr']:.1f} F={g['noise_factor']:.1f} n={g['n_transits']} oe_sig={g['odd_even_sigma']:.2f} sec={g['secondary_depth']*1e6:.0f} ppm ({g['secondary_snr']:.1f}) sec_any={g['secondary_anywhere_snr']:.1f}@{g['secondary_anywhere_phase']:.2f} shape={g['shape_ratio']:.2f} pl_corr={g['phase_locked_corr']}", f'binary_{tic}', cat_P=s['period_days'])
    for k, v in info.items(): print(k, v)

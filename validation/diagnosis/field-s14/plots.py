# Plots for field-s14 periodic signals, dips, and two extra stars. Run: ../scripts/py plots.py
import json, glob, os
import numpy as np
import matplotlib; matplotlib.use('Agg')
import matplotlib.pyplot as plt
from astropy.io import fits
V = '/Users/marchica/Progetti/naturae-transits/validation'
OUT = os.path.dirname(os.path.abspath(__file__))
D = json.load(open(V + '/results/field-s14.json'))['stars']

def sliding_median(t, f, window):
    half = window / 2
    lo = np.searchsorted(t, t - half, 'left'); hi = np.searchsorted(t, t + half, 'right')
    return np.array([np.median(f[a:b]) for a, b in zip(lo, hi)])

def clean_py(t, f, e, q, window=1.0, clip=5.0):
    ok = (q == 0) & np.isfinite(t) & np.isfinite(f) & np.isfinite(e) & (e > 0)
    t, f, e = t[ok], f[ok], e[ok]
    o = np.argsort(t, kind='stable'); t, f, e = t[o], f[o], e[o]
    norm = np.median(f); f, e = f / norm, e / norm
    tr = sliding_median(t, f, window); f, e = f / tr, e / tr
    sig = 1.4826 * np.median(np.abs(f - 1))
    k = f <= 1 + clip * sig
    return t[k], f[k], e[k], tr[k]

def load(tic):
    fn = glob.glob(f'{V}/data/{tic}/*-s_lc.fits')[0]
    with fits.open(fn) as h:
        d = h[1].data
        r = {k: np.array(d[k], float) for k in ['TIME', 'PDCSAP_FLUX', 'PDCSAP_FLUX_ERR', 'SAP_FLUX', 'SAP_BKG']}
        r['Q'] = np.array(d['QUALITY'], int)
    ok = (r['Q'] == 0) & np.isfinite(r['PDCSAP_FLUX']) & np.isfinite(r['TIME'])
    norm = np.median(r['PDCSAP_FLUX'][ok])
    t, f, e, tr = clean_py(r['TIME'], r['PDCSAP_FLUX'], r['PDCSAP_FLUX_ERR'], r['Q'])
    return dict(r=r, ok=ok, norm=norm, t=t, f=f, e=e, tr=tr)

def binned(x, y, lo, hi, n):
    ed = np.linspace(lo, hi, n + 1); c = 0.5 * (ed[1:] + ed[:-1])
    m = np.array([np.mean(y[(x >= a) & (x < b)]) if np.any((x >= a) & (x < b)) else np.nan for a, b in zip(ed[:-1], ed[1:])])
    return c, m

def fold(t, f, P, t0, off=0.0):
    return ((t - t0 - off * P + P / 2) % P) - P / 2

def ylims(f):
    s = 1.4826 * np.median(np.abs(f - 1)) 
    return s

def segments(t):
    i = np.where(np.diff(t) > 0.5)[0]
    return [(t[0] if k == 0 else t[i[k - 1] + 1], t[i[k]] if k < len(i) else t[-1]) for k in range(len(i) + 1)]

if __name__ == '__main__':
    for s in D:
        p = s['periodic']
        if not p: continue
        tic = s['tic']; L = load(tic); r = L['r']; ok = L['ok']; t, f = L['t'], L['f']
        P, t0, dur = p['period_days'], p['t0_btjd'], p['duration_days']
        ep = t0 + np.arange(-2000, 2000) * P; ep = ep[(ep > t.min() - 1) & (ep < t.max() + 1)]
        fig = plt.figure(figsize=(16, 10)); gs = fig.add_gridspec(3, 2)
        a = fig.add_subplot(gs[0, :]); b = fig.add_subplot(gs[1, :], sharex=a)
        a.plot(r['TIME'][ok], r['PDCSAP_FLUX'][ok] / L['norm'], ',k'); a.set_ylabel('PDCSAP/median')
        b.plot(t, f, ',k'); b.set_ylabel('cleaned')
        if len(ep) < 80:
            for x in ep: a.axvline(x, color='r', lw=.6, alpha=.6); b.axvline(x, color='r', lw=.6, alpha=.6)
        else:
            a.text(.01, .9, f'{len(ep)} epochs (not drawn)', transform=a.transAxes)
        sd = ylims(f); 
        lo = min(f.min(), 1 - 8 * sd) if p['depth'] > 8 * sd else 1 - 8 * sd
        b.set_ylim(min(np.percentile(f, .05) - sd, 1 - 6 * sd), 1 + 5 * sd)
        c = fig.add_subplot(gs[2, 0]); d = fig.add_subplot(gs[2, 1])
        for ax, off, nm in [(c, 0.0, 'primary'), (d, 0.5, 'phase 0.5')]:
            ph = fold(t, f, P, t0, off); w = min(3 * dur, P / 2)
            m = np.abs(ph) < w
            ax.plot(ph[m], f[m], '.', color='0.7', ms=2)
            cc, mm = binned(ph[m], f[m], -w, w, 40); ax.plot(cc, mm, 'o-r', ms=3)
            ax.set_title(f'{nm} fold, P={P:.5f} d, +-{w:.3f} d'); ax.set_xlabel('phase (d)')
            ax.set_ylim(np.nanmin(mm) - 2 * sd, 1 + 4 * sd)
        fig.suptitle(f"TIC {tic}  Tmag {s['tmag']:.2f}  P={P:.4f} d  depth={p['depth']:.4f}  snr={p['snr']:.1f}  snr_white={p['snr_white']:.0f}  F={p['noise_factor']:.1f}  n={p['n_transits']}  flags={p['flags']}", fontsize=10)
        fig.tight_layout(); fig.savefig(f'{OUT}/periodic_{tic}.png', dpi=70); plt.close(fig)
    # dips per star
    for s in D:
        if not s['dips']: continue
        tic = s['tic']; L = load(tic); r = L['r']; ok = L['ok']; t, f = L['t'], L['f']
        fig, ax = plt.subplots(3, 1, figsize=(16, 9), sharex=True)
        ax[0].plot(r['TIME'][ok], r['PDCSAP_FLUX'][ok] / L['norm'], ',k'); ax[0].set_ylabel('PDCSAP/med')
        ax[1].plot(t, f, ',k'); sd = ylims(f); ax[1].set_ylim(min(np.percentile(f, .05) - sd, 1 - 6 * sd), 1 + 5 * sd)
        bk = r['SAP_BKG']; ax[2].plot(r['TIME'][ok], bk[ok] / np.nanmedian(bk[ok]), ',g'); ax[2].set_ylabel('SAP_BKG/med')
        for dd in s['dips']:
            for x in ax: x.axvspan(dd['t0_btjd'] - dd['duration_days'] / 2, dd['t0_btjd'] + dd['duration_days'] / 2, color='orange' if dd['matches_periodic'] else 'magenta', alpha=.4)
        fig.suptitle(f"TIC {tic} Tmag {s['tmag']:.2f}: {len(s['dips'])} dips (orange=matches periodic, magenta=other)", fontsize=10)
        fig.tight_layout(); fig.savefig(f'{OUT}/dips_{tic}.png', dpi=70); plt.close(fig)
    # extra stars
    for tic in [7584049, 7694175]:
        L = load(tic); r = L['r']; ok = L['ok']; t, f = L['t'], L['f']
        n = 4 if tic == 7584049 else 2
        fig = plt.figure(figsize=(16, 10)); gs = fig.add_gridspec(3, 2)
        a = fig.add_subplot(gs[0, :]); b = fig.add_subplot(gs[1, :], sharex=a)
        a.plot(r['TIME'][ok], r['PDCSAP_FLUX'][ok] / L['norm'], ',k'); b.plot(t, f, ',k')
        sd = ylims(f); b.set_ylim(np.percentile(f, .05) - sd, np.percentile(f, 99.95) + sd)
        a.set_title(f'TIC {tic} raw'); b.set_title('cleaned (1-d sliding median divided out)')
        if tic == 7584049:
            P = 0.887
            # refine P by simple phase-dispersion on cleaned data
            Ps = np.linspace(0.88, 0.894, 1401)
            def disp(P):
                ph = (t / P) % 1; bi = (ph * 50).astype(int)
                return sum(np.var(f[bi == k]) * (bi == k).sum() for k in range(50) if (bi == k).sum() > 1)
            Pb = Ps[np.argmin([disp(x) for x in Ps])]; print('7584049 refined P', Pb)
            for ax, PP, nm in [(fig.add_subplot(gs[2, 0]), Pb, 'P'), (fig.add_subplot(gs[2, 1]), 2 * Pb, '2P')]:
                ph = (t % PP) / PP; ax.plot(ph, f, '.', color='0.7', ms=1)
                cc, mm = binned(ph, f, 0, 1, 50); ax.plot(cc, mm, 'o-r', ms=3); ax.set_title(f'fold {nm}={PP:.5f} d')
                ax.set_ylim(np.nanmin(mm) - 3 * sd, np.nanmax(mm) + 3 * sd)
        else:
            ax = fig.add_subplot(gs[2, :]); ax.plot(r['TIME'][ok], r['SAP_BKG'][ok], ',g'); ax.set_title('SAP_BKG')
        fig.tight_layout(); fig.savefig(f'{OUT}/extra_{tic}.png', dpi=70); plt.close(fig)

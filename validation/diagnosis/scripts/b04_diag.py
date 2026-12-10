"""Per-star diagnosis of the 14 binaries of binaries.csv that engine 0.4 does not
identify as non-planets. Writes plots and a JSON of measured numbers to
validation/diagnosis/binaries-0.4/.

Run: python3 b04_diag.py
"""
import json, sys
import numpy as np
import matplotlib
matplotlib.use('Agg')
import matplotlib.pyplot as plt
sys.path.insert(0, __file__.rsplit('/', 1)[0])
from b04_lib import *

DURS_H = [1, 4 / 3, 2, 3, 4, 6, 8, 12]


def best_epoch(t, f, e, P):
    """Deepest box (highest white snr) at period P over durations DURS_H."""
    best = None
    for h in DURS_H:
        d = h / 24
        if d > 0.25 * P:
            continue
        g, dep, err, snr = phase_scan(t, f, e, P, t[0], d)
        i = np.nanargmax(snr)
        if best is None or snr[i] > best[0]:
            best = (snr[i], t[0] + g[i] * P, d, dep[i])
    return best


def binned(ph, y, nb=200):
    edges = np.linspace(0, 1, nb + 1)
    k = np.clip(np.digitize(ph, edges) - 1, 0, nb - 1)
    m = np.array([np.median(y[k == i]) if np.any(k == i) else np.nan for i in range(nb)])
    return (edges[:-1] + edges[1:]) / 2, m


def main():
    recs = binaries_record()
    out = {}
    for tic, cls in ESCAPED.items():
        r = recs[tic]
        sec, Pc = r['sector'], r['period_days']
        tr, fr, er = load_raw(tic, sec)
        tc, fc, ec = load_clean(tic, sec)
        rep = report(tic, sec)
        sig = rep['periodic'][0] if rep['periodic'] else None
        Fsec = rep['sectors'][0]['noise_factor']
        # epoch at the catalogue period: from the engine when it matched, else measured
        P_cat = Pc
        if sig and abs(sig['period_days'] / Pc - 1) < 0.01:
            # matched: fold at the engine's period (one-sector epoch drift is smaller)
            t0, dur, Pc = sig['t0_btjd'], sig['duration_days'], sig['period_days']
        else:
            _, t0, dur, _ = best_epoch(tc, fc, ec, Pc)
        # primary measured on the clean and on the raw (pre-detrending) curves, at P_cat
        pd_c, pe_c = box_stats(tc, fc, ec, Pc, t0, dur)
        pd_r, pe_r = box_stats(tr, fr, er, Pc, t0, dur)
        # secondary: best box at any phase outside +-1.5 durations of the primary
        exc = 1.5 * dur / Pc
        g, dep, err, snr = phase_scan(tc, fc, ec, Pc, t0, dur, exclude=exc)
        i = np.nanargmax(snr)
        g5, dep5, err5, snr5 = phase_scan(tc, fc, ec, Pc, t0 + Pc / 2, dur, step=1.0)
        # raw-curve peak-to-peak of the binned fold at P_cat (pre-detrending amplitude)
        ph_r = ((tr - t0) / Pc) % 1
        _, mb = binned(ph_r, fr, 100)
        amp_raw = np.nanmax(mb) - np.nanmin(mb)
        ph_c = ((tc - t0) / Pc) % 1
        _, mbc = binned(ph_c, fc, 100)
        amp_clean = np.nanmax(mbc) - np.nanmin(mbc)
        # out-of-eclipse variability of raw fold (excluding primary and best secondary)
        rec = dict(
            tic=tic, sector=sec, P_cat=P_cat, P_fold=Pc, classification=cls, F_sector=Fsec,
            t0_used=t0, dur_used_h=dur * 24,
            primary_depth_clean=pd_c, primary_snrw_clean=pd_c / pe_c,
            primary_depth_raw=pd_r,
            sec_any_phase=float(g[i]), sec_any_depth=float(dep[i]), sec_any_snrw=float(snr[i]),
            sec_half_depth=float(dep5[0]), sec_half_snrw=float(snr5[0]),
            amp_raw_fold=float(amp_raw), amp_clean_fold=float(amp_clean),
            engine_signal=sig, engine_variables=rep['variables'],
            weak_peak=r['weak_peak'], n_dips=len(rep['dips']),
        )
        if sig:
            Fv = sig['vetting_noise_factor']
            rec['sec_any_snr_over_Fv'] = rec['sec_any_snrw'] / Fv
        out[tic] = rec
        plot(tic, sec, P_cat, Pc, t0, dur, tr, fr, tc, fc, sig, rec)
        print(tic, cls, 'P=%.4f dur=%.2fh pdep=%.4f/raw %.4f sec@%.3f dep=%.5f snrw=%.1f half=%.5f amp_raw=%.4f amp_clean=%.4f Fsec=%.1f'
              % (Pc, dur * 24, pd_c, pd_r, g[i], dep[i], snr[i], dep5[0], amp_raw, amp_clean, Fsec))
    json.dump(out, open(OUT + '/stars.json', 'w'), indent=1, default=float)


def plot(tic, sec, P_cat, Pc, t0, dur, tr, fr, tc, fc, sig, rec):
    fig = plt.figure(figsize=(13, 9))
    gs = fig.add_gridspec(3, 3, height_ratios=[1, 1, 1.2])
    a = fig.add_subplot(gs[0, :])
    a.plot(tr, fr, ',', color='0.3')
    a.set_title(f'TIC {tic} s{sec}  P_cat {P_cat:.5f} d, folds at {Pc:.5f} d  ({rec["classification"]})  raw PDCSAP / median')
    a = fig.add_subplot(gs[1, :])
    a.plot(tc, fc, ',', color='0.3')
    for k in range(int(np.floor((tc[0] - t0) / Pc)), int(np.ceil((tc[-1] - t0) / Pc)) + 1):
        a.axvline(t0 + k * Pc, color='C0', lw=0.4, alpha=0.5)
    a.set_title('engine-cleaned (detrended) curve; blue lines: primary epochs at P_cat')
    for j, (mult, name) in enumerate([(1, 'P'), (2, '2 P'), (0.5, 'P / 2')]):
        P = Pc * mult
        a = fig.add_subplot(gs[2, j])
        ph = ((tc - t0) / P + 0.25) % 1 - 0.25
        a.plot(ph, fc, ',', color='0.6', alpha=0.5)
        o = np.argsort(ph)
        x, m = binned((ph + 0.25) % 1, fc, 200)
        a.plot(x - 0.25, m, '-', color='k', lw=1)
        phr = ((tr - t0) / P + 0.25) % 1 - 0.25
        xr, mr = binned((phr + 0.25) % 1, fr, 200)
        a.plot(xr - 0.25, mr, '-', color='C1', lw=0.8, label='raw (binned)')
        if sig:
            ps = sig['period_days']
            # engine box drawn at its own epoch folded on P
            for kk in range(-1, 3):
                c = ((sig['t0_btjd'] - t0) / P + kk * ps / P)
                c = (c + 0.25) % 1 - 0.25
                hw = sig['duration_days'] / P / 2
                a.plot([c - hw, c - hw, c + hw, c + hw], [1, 1 - sig['depth'], 1 - sig['depth'], 1],
                       color='r', lw=1)
        lo = np.nanpercentile(fc, 0.5)
        a.set_ylim(min(lo, 1 - 1.3 * max(rec['primary_depth_clean'], 1e-3)), np.nanpercentile(fc, 99.8) + 0.002)
        a.set_xlim(-0.25, 0.75)
        a.set_title(f'fold at {name} = {P:.4f} d')
        if j == 0:
            a.axvline(rec['sec_any_phase'] if rec['sec_any_phase'] < 0.75 else rec['sec_any_phase'] - 1,
                      color='g', lw=0.6, ls='--')
            a.legend(fontsize=7, loc='lower right')
    s = 'no periodic signal'
    if sig:
        s = (f"engine: P {sig['period_days']:.4f} dur {sig['duration_days']*24:.2f} h depth {sig['depth']:.4f} "
             f"snr {sig['snr']:.1f} snr_white {sig['snr_white']:.1f} F {sig['noise_factor']:.2f} Fv {sig['vetting_noise_factor']:.2f} "
             f"oe {sig['odd_even_sigma']:.2f} sec {sig['secondary_snr']:.2f} flags {sig['flags']}")
    fig.text(0.01, 0.005, s + f"\nbest box outside primary at P: phase {rec['sec_any_phase']:.3f} depth {rec['sec_any_depth']:.5f} snr_white {rec['sec_any_snrw']:.1f}; green dashed line",
             fontsize=8)
    fig.tight_layout(rect=(0, 0.04, 1, 1))
    fig.savefig(f'{OUT}/{tic}.png', dpi=90)
    plt.close(fig)


if __name__ == '__main__':
    main()

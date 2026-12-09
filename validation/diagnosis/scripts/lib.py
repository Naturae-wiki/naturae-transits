"""Shared helpers for the false-alarm diagnosis (scratch, not part of the repo).

Run every script with:
  uv run --offline --with numpy --with astropy --with matplotlib python <script>.py
"""
import json, os, subprocess
import numpy as np

R = '/Users/marchica/Progetti/naturae-transits'
BIN = R + '/target/release/naturae-transits'
HERE = '/tmp/naturae-diagnosis'
FILES = json.load(open(HERE + '/files.json'))
GAP = 0.5 / 24


def quiet():
    q = json.load(open(R + '/validation/results/quiet-candidates.json'))
    return [c for c in q['candidates'] if c['verdict'] != 'faint']


def planets():
    return json.load(open(R + '/validation/results/planets.json'))['stars']


def inject():
    return json.load(open(R + '/validation/results/inject.json'))


def load_clean(tic, sec):
    a = np.loadtxt(f'{HERE}/clean/{tic}_s{sec}.csv', delimiter=',', skiprows=1)
    return a[:, 0], a[:, 1], a[:, 2]


def load_raw(tic, sec):
    from astropy.io import fits
    with fits.open(FILES[f'{tic}_{sec}']) as h:
        d = h[1].data
        t = np.array(d['TIME'], float)
        f = np.array(d['PDCSAP_FLUX'], float)
        e = np.array(d['PDCSAP_FLUX_ERR'], float)
        sap = np.array(d['SAP_FLUX'], float)
        bkg = np.array(d['SAP_BKG'], float)
        q = np.array(d['QUALITY'], int)
    return dict(time=t, flux=f, err=e, sap=sap, bkg=bkg, quality=q)


def sliding_median(t, f, window):
    half = window / 2
    lo = np.searchsorted(t, t - half, 'left')
    hi = np.searchsorted(t, t + half, 'right')
    return np.array([np.median(f[a:b]) for a, b in zip(lo, hi)])


def clean_py(t, f, e, q, window=1.0, clip=5.0):
    """Python copy of prepare::clean_sector (verified against `dump`)."""
    ok = (q == 0) & np.isfinite(t) & np.isfinite(f) & np.isfinite(e) & (e > 0)
    t, f, e = t[ok], f[ok], e[ok]
    o = np.argsort(t, kind='stable')
    t, f, e = t[o], f[o], e[o]
    norm = np.median(f)
    f, e = f / norm, e / norm
    tr = sliding_median(t, f, window)
    f, e = f / tr, e / tr
    sig = 1.4826 * np.median(np.abs(f - 1))
    k = f <= 1 + clip * sig
    return t[k], f[k], e[k], tr[k]


def box_series(t, f, e, dur, min_points=5):
    """Engine dip statistic: box of length `dur` centred on every point.
    Returns depth, depth_err, snr, n (NaN where fewer than min_points)."""
    w = 1 / e**2
    y = f - np.median(f)
    pw = np.concatenate([[0], np.cumsum(w)])
    ph = np.concatenate([[0], np.cumsum(w * y)])
    lo = np.searchsorted(t, t - dur / 2, 'left')
    hi = np.searchsorted(t, t + dur / 2, 'right')
    n = hi - lo
    sw = pw[hi] - pw[lo]
    sh = ph[hi] - ph[lo]
    depth = -sh / sw
    err = 1 / np.sqrt(sw)
    snr = depth / err
    bad = n < min_points
    depth[bad] = np.nan; err[bad] = np.nan; snr[bad] = np.nan
    return depth, err, snr, n


def robust_std(x):
    x = x[np.isfinite(x)]
    return 1.4826 * np.median(np.abs(x - np.median(x)))


def in_transit(t, P, t0, dur, scale=1.0):
    d = dur * scale
    return ((t - t0 + d / 2) % P) < d


def gaps(t):
    """List of (start, end) of gaps > 0.5 h, plus curve ends."""
    dt = np.diff(t)
    i = np.where(dt > GAP)[0]
    return [(t[k], t[k + 1]) for k in i]


def dist_to_gap(t, x):
    """Distance from time x to nearest gap edge or curve end (days)."""
    edges = [t[0], t[-1]]
    for a, b in gaps(t):
        if a <= x <= b:
            return 0.0
        edges += [a, b]
    return float(np.min(np.abs(np.array(edges) - x)))


def segments(t, min_gap=0.5):
    """Contiguous segments separated by gaps > min_gap days (orbits)."""
    dt = np.diff(t)
    cut = np.where(dt > min_gap)[0]
    starts = np.concatenate([[0], cut + 1])
    ends = np.concatenate([cut, [len(t) - 1]])
    return [(t[a], t[b]) for a, b in zip(starts, ends)]


def binned(t, f, e, dur, fill=0.8):
    """Non-overlapping bins of length dur, only bins with >= fill of the
    expected 2-min cadences. Returns weighted mean y, engine err, n."""
    y = f - np.median(f)
    w = 1 / e**2
    out = []
    exp_n = dur / (2 / 1440)
    for a, b in segments(t, GAP):
        edges = np.arange(a, b, dur)
        for x0 in edges:
            k = (t >= x0) & (t < x0 + dur)
            n = k.sum()
            if n >= fill * exp_n:
                sw = w[k].sum()
                out.append(((w[k] * y[k]).sum() / sw, 1 / np.sqrt(sw), y[k].mean(), n))
    return np.array(out)

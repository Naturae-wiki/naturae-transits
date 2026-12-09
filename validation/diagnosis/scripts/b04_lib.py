"""Helpers for the engine-0.4 binaries diagnosis (validation/diagnosis/binaries-0.4).

Held-out rule: never touch sector 40, planets-d.csv or binaries-b.csv. Every
loader here refuses a sector-40 file.
"""
import glob, json, os, subprocess
import numpy as np

R = '/Users/marchica/Progetti/naturae-transits'
BIN = '/tmp/heldout/nt-0.4'
V30 = '/tmp/choice-0.4/var-30'
WORK = '/tmp/bin04'
PARAMS = V30 + '/params.json'
OUT = R + '/validation/diagnosis/binaries-0.4'

ESCAPED = {
    # tic: engine-0.4 classification on binaries.csv (var-30 run)
    1103432: 'matched_not_flagged', 1220444: 'matched_not_flagged',
    2234723: 'matched_not_flagged', 2353789: 'matched_not_flagged',
    2758565: 'matched_not_flagged', 5969274: 'matched_not_flagged',
    6518047: 'matched_not_flagged', 7418947: 'matched_not_flagged',
    9209932: 'matched_not_flagged',
    101462: 'no_signal', 927579: 'no_signal', 2595273: 'no_signal',
    5506314: 'no_signal',
    4254645: 'other_period_not_flagged',
}


def fits_path(tic, sec):
    assert int(sec) != 40, 'sector 40 is held out'
    fs = [f for f in glob.glob(f'{R}/validation/data/{tic}/*.fits')
          if f'-s{int(sec):04d}-' in f]
    assert len(fs) == 1, (tic, sec, fs)
    return fs[0]


def load_raw(tic, sec):
    """PDCSAP, QUALITY == 0, finite, normalised by the median (before detrending)."""
    from astropy.io import fits
    with fits.open(fits_path(tic, sec)) as h:
        d = h[1].data
        t = np.array(d['TIME'], float)
        f = np.array(d['PDCSAP_FLUX'], float)
        e = np.array(d['PDCSAP_FLUX_ERR'], float)
        q = np.array(d['QUALITY'], int)
    ok = (q == 0) & np.isfinite(t) & np.isfinite(f) & np.isfinite(e) & (e > 0)
    t, f, e = t[ok], f[ok], e[ok]
    o = np.argsort(t, kind='stable')
    t, f, e = t[o], f[o], e[o]
    m = np.median(f)
    return t, f / m, e / m


def load_clean(tic, sec, cache=WORK + '/clean'):
    """Engine-cleaned curve via `nt-0.4 dump` (cached)."""
    os.makedirs(cache, exist_ok=True)
    p = f'{cache}/{tic}_s{sec}.csv'
    if not os.path.exists(p):
        subprocess.run([BIN, 'dump', '--csv', p, fits_path(tic, sec)],
                       check=True, capture_output=True)
    a = np.loadtxt(p, delimiter=',', skiprows=1)
    return a[:, 0], a[:, 1], a[:, 2]


def box_stats(t, f, e, P, t0, dur):
    """bls::box_stats: weighted mean deficit below the median in the box."""
    w = 1 / e**2
    y = f - np.median(f)
    k = ((t - t0 + dur / 2) % P) < dur
    W = w[k].sum()
    if W <= 0:
        return 0.0, np.inf
    return -(w[k] * y[k]).sum() / W, 1 / np.sqrt(W)


def phase_scan(t, f, e, P, t0, dur, step=None, exclude=None):
    """Box depth / white snr at every phase offset (in units of P) on a grid.
    exclude: half-width (phase units) around 0 (and 1) to skip.
    Returns arrays phase, depth, err, snr."""
    if step is None:
        step = max(dur / P / 4, 1e-3)
    w = 1 / e**2
    y = f - np.median(f)
    ph = ((t - t0) / P) % 1.0
    # sort by phase, cumulative sums over a doubled array for wrap
    o = np.argsort(ph, kind='stable')
    phs = np.concatenate([ph[o], ph[o] + 1])
    ws = np.concatenate([w[o], w[o]])
    hs = np.concatenate([(w * y)[o], (w * y)[o]])
    cw = np.concatenate([[0], np.cumsum(ws)])
    ch = np.concatenate([[0], np.cumsum(hs)])
    grid = np.arange(0, 1, step)
    hw = dur / P / 2
    # window [c - hw, c + hw), shifted by +1 so it never wraps in the doubled array
    lo = np.searchsorted(phs, grid - hw + 1, 'left')
    hi = np.searchsorted(phs, grid + hw + 1, 'left')
    W = cw[hi] - cw[lo]
    H = ch[hi] - ch[lo]
    with np.errstate(divide='ignore', invalid='ignore'):
        depth = -H / W
        err = 1 / np.sqrt(W)
    snr = depth / err
    if exclude is not None:
        bad = (grid < exclude) | (grid > 1 - exclude)
        snr = np.where(bad, np.nan, snr)
    snr = np.where(W > 0, snr, np.nan)
    return grid, depth, err, snr


def report(tic, sec, params=PARAMS, cache=WORK + '/reports', tag=''):
    os.makedirs(cache, exist_ok=True)
    p = f'{cache}/{tic}_s{sec}{tag}.json'
    if not os.path.exists(p):
        subprocess.run([BIN, 'analyze', fits_path(tic, sec), '--params', params,
                        '--out', p], check=True, capture_output=True)
    return json.load(open(p))


def binaries_record():
    d = json.load(open(V30 + '/binaries.json'))
    return {s['tic']: s for s in d['stars']}

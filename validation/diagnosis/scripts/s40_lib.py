"""Helpers for the by-eye classification of the engine 0.5 held-out run (field-s40, planets D, binaries B).

Run scripts with ./py <script>.py (uv, offline). Cleaned curves come from the release binary
(`nt-0.5 dump`), cached under /tmp/s40dump; raw curves from the SPOC file in validation/data/<tic>/.
"""
import glob, json, os, subprocess
import numpy as np

R = '/Users/marchica/Progetti/naturae-transits'
V = R + '/validation'
OUT = V + '/diagnosis/field-s40'
BIN = '/tmp/heldout/nt-0.5'
CACHE = '/tmp/s40dump'
# engine flags that mark a likely eclipsing binary (PhaseLocked is new in 0.5)
BADFLAGS = {'OddEvenMismatch', 'SecondaryEclipse', 'VShaped', 'TooDeep', 'PhaseLocked'}


def results(name):
    return {s['tic']: s for s in json.load(open(f'{V}/results/{name}.json'))['stars']}


def fitsfile(tic, sector):
    return glob.glob(f'{V}/data/{tic}/*-s{sector:04d}-*-s_lc.fits')[0]


def load(tic, sector):
    from astropy.io import fits
    fn = fitsfile(tic, sector)
    with fits.open(fn) as h:
        d = h[1].data
        r = {k: np.array(d[k], float) for k in ['TIME', 'PDCSAP_FLUX', 'SAP_FLUX', 'SAP_BKG']}
        r['Q'] = np.array(d['QUALITY'], int)
        r['hdr'] = dict(h[0].header)
    ok = (r['Q'] == 0) & np.isfinite(r['PDCSAP_FLUX']) & np.isfinite(r['TIME'])
    os.makedirs(CACHE, exist_ok=True)
    csv = f'{CACHE}/{tic}_s{sector}.csv'
    if not os.path.exists(csv):
        subprocess.run([BIN, 'dump', '--csv', csv, fn], check=True, capture_output=True)
    a = np.loadtxt(csv, delimiter=',', skiprows=1)
    return dict(r=r, ok=ok, norm=np.median(r['PDCSAP_FLUX'][ok]), t=a[:, 0], f=a[:, 1], e=a[:, 2])


def mad(f):
    return 1.4826 * np.median(np.abs(f - np.median(f)))


def binned(x, y, lo, hi, n):
    ed = np.linspace(lo, hi, n + 1); c = 0.5 * (ed[1:] + ed[:-1])
    m = np.array([np.mean(y[(x >= a) & (x < b)]) if np.any((x >= a) & (x < b)) else np.nan for a, b in zip(ed[:-1], ed[1:])])
    return c, m


def phase(t, P, t0):
    """Phase in [-0.25, 0.75) so that the primary (0) and phase 0.5 are both away from the edges."""
    return ((t - t0) / P + 0.25) % 1 - 0.25


def segments(t, gap=0.5):
    i = np.where(np.diff(t) > gap)[0]
    st = np.r_[t[0], t[i + 1]]; en = np.r_[t[i], t[-1]]
    return list(zip(st, en))


def epochs_in_data(t, P, t0, dur, frac=0.5):
    """Epochs whose box [tc-dur/2, tc+dur/2] has at least `frac` of the expected 2-min cadences."""
    ep = t0 + np.arange(int(np.floor((t.min() - t0) / P)) - 1, int(np.ceil((t.max() - t0) / P)) + 2) * P
    n_exp = dur / (2 / 1440)
    return [tc for tc in ep if np.sum(np.abs(t - tc) < dur / 2) >= frac * n_exp]


def box_scan(t, f, P, durs=(2 / 24, 3 / 24, 4 / 24, 6 / 24), nph=3000):
    """Best box at a fixed period: returns (depth, t0, dur, snr) maximising the depth / error."""
    best = (0, 0, 0, -np.inf)
    s = mad(f); med = np.median(f)
    for dur in durs:
        for p0 in np.linspace(0, 1, nph, endpoint=False):
            t0 = t.min() + p0 * P
            ph = ((t - t0) / P + 0.5) % 1 - 0.5
            k = np.abs(ph * P) < dur / 2
            n = k.sum()
            if n < 10: continue
            dep = med - np.mean(f[k]); snr = dep / (s / np.sqrt(n))
            if snr > best[3]: best = (dep, t0, dur, snr)
    return best


def lomb(t, f, fmax=30):
    from astropy.timeseries import LombScargle
    fr = np.linspace(0.02, fmax, 30000)
    return fr, LombScargle(t, f).power(fr)

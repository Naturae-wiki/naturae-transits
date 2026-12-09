"""Python replicas of the engine's dip search, plus per-event statistics of a periodic box."""
import numpy as np
from lib import box_series

SINGLE_H = [1, 2, 3, 4, 6, 8]

def dips(t, f, e, snr_min=8.0, max_dips=5, F=None, durs_h=SINGLE_H):
    """dips::search. F: optional {hours: noise factor} dividing the snr before the cut."""
    cands = []
    for h in durs_h:
        D = h / 24
        depth, err, snr, n = box_series(t, f, e, D)
        if F is not None:
            snr = snr / F[h]
        k = np.where(np.isfinite(snr) & (snr >= snr_min))[0]
        for i in k:
            cands.append((snr[i], t[i], D, depth[i], i))
    cands.sort(key=lambda c: (-c[0], c[1], c[2]))
    acc = []
    for c in cands:
        if len(acc) >= max_dips:
            break
        if not any(a[1] - a[2] / 2 <= c[1] + c[2] / 2 and c[1] - c[2] / 2 <= a[1] + a[2] / 2 for a in acc):
            acc.append(c)
    acc.sort(key=lambda c: c[1])
    return [dict(t0=float(c[1]), duration=float(c[2]), snr=float(c[0]), depth=float(c[3])) for c in acc]

def events(t, f, e, P, t0, dur):
    """Per-epoch stats of the box (engine weights, median level, epoch = floor((t-t0+dur/2)/P))."""
    w = 1 / e**2
    y = f - np.median(f)
    x = t - t0 + dur / 2
    inb = (x % P) < dur
    ep = np.floor(x / P).astype(int)
    out = []
    k0 = int(np.floor((t[0] - t0 + dur / 2) / P)); k1 = int(np.floor((t[-1] - t0 + dur / 2) / P))
    for k in range(k0, k1 + 1):
        s = inb & (ep == k)
        n = int(s.sum())
        exp_n = dur / (2 / 1440)
        if n:
            W = w[s].sum(); d = -(w[s] * y[s]).sum() / W; er = 1 / np.sqrt(W)
            out.append(dict(epoch=k, centre=t0 + k * P, n=n, cover=n / exp_n, depth=d, err=er, snr=d / er))
        else:
            out.append(dict(epoch=k, centre=t0 + k * P, n=0, cover=0.0, depth=np.nan, err=np.nan, snr=np.nan))
    return out

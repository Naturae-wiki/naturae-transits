"""Python replica of transit-core bls::search (engine grid, 20-min bins, durations 3..18 bins,
duty cap 0.15, depth against the median, error from flux_err). Returns, for every trial
duration, the best box over the whole grid, so a per-duration noise factor can be applied."""
import numpy as np, subprocess
from lib import BIN

DUR_BINS = [3, 4, 6, 9, 12, 18]
BW = 20 / 1440

def grid(baseline):
    d_min = DUR_BINS[0] * BW
    df = d_min / baseline**2
    f0 = 1 / 0.5
    k = np.arange(0, int((f0 - 2 / baseline) / df) + 3)
    f = f0 - k * df
    P = 1 / f[f > 0]
    return P[P <= baseline / 2]

def search(t, f, e, mask=None, keep_scores=False):
    if mask is not None:
        t, f, e = t[mask], f[mask], e[mask]
    w = 1 / e**2
    wy = w * (f - np.median(f))
    dt = t - t[0]
    P = grid(t[-1] - t[0])
    best = {m: (-np.inf, None) for m in DUR_BINS}
    overall = (-np.inf, None)
    scores = np.full(len(P), np.nan) if keep_scores else None
    for i, p in enumerate(P):
        nb = int(np.floor(p / BW))
        idx = np.minimum(np.floor((dt % p) / p * nb).astype(int), nb - 1)
        bw_ = np.bincount(idx, w, nb); bh = np.bincount(idx, wy, nb)
        cw = np.concatenate([[0], np.cumsum(np.concatenate([bw_, bw_]))])
        ch = np.concatenate([[0], np.cumsum(np.concatenate([bh, bh]))])
        top = -np.inf
        for m in DUR_BINS:
            if not (m < nb and m <= 0.15 * nb):
                continue
            s = np.arange(nb)
            W = cw[s + m] - cw[s]; H = ch[s + m] - ch[s]
            ok = W > 0
            snr = np.where(ok, -H / np.sqrt(np.where(ok, W, 1)), -np.inf)
            j = int(np.argmax(snr)); v = snr[j]
            if v > best[m][0]:
                best[m] = (v, dict(period=p, t0=t[0] + (j + m / 2) * p / nb, duration=m * p / nb,
                                   depth=-H[j] / W[j], snr=v, m=m))
            top = max(top, v)
            if v > overall[0]:
                overall = (v, best[m][1])
        if keep_scores:
            scores[i] = top
    return overall[1], {m: b[1] for m, b in best.items()}, scores

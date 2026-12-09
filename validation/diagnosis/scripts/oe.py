"""Question E helpers: odd/even statistics of a periodic box, several variants."""
import numpy as np

# two-sided Student-t critical values at p = 0.0027 (the 3-sigma equivalent), by degrees of freedom
T3 = {1: 235.8, 2: 19.21, 3: 9.22, 4: 6.62, 5: 5.51, 6: 4.90, 7: 4.53, 8: 4.29, 9: 4.11, 10: 3.96,
      12: 3.76, 15: 3.59, 20: 3.45, 30: 3.29, 60: 3.13, 10**9: 3.0}
def tcrit(dof):
    ks = sorted(T3)
    for k in ks:
        if dof <= k:
            return T3[k]
    return 3.0


def wmean(w, y):
    W = w.sum()
    return (-(w * y).sum() / W, 1 / np.sqrt(W)) if W > 0 else (np.nan, np.nan)


def per_event(t, f, e, P, t0, dur, centres=None, local=False, min_pts=3):
    """Depth of each epoch (engine weights, median level, or a local line if local=True).
    centres: optional per-epoch centre times (dict epoch -> centre) replacing t0 + k P."""
    w = 1 / e**2
    level = np.median(f)
    k0 = int(np.floor((t[0] - t0) / P)) - 1; k1 = int(np.floor((t[-1] - t0) / P)) + 1
    out = []
    for k in range(k0, k1 + 1):
        c = centres.get(k, t0 + k * P) if centres else t0 + k * P
        s = np.abs(t - c) < dur / 2  # engine uses half-open window; negligible here
        if s.sum() < min_pts:
            continue
        if local:
            o = (np.abs(t - c) > 0.75 * dur) & (np.abs(t - c) < 0.75 * dur + max(dur, 0.25))
            if o.sum() < 20:
                continue
            A = np.vstack([np.ones(o.sum()), t[o] - c]).T
            coef, *_ = np.linalg.lstsq(A * np.sqrt(w[o])[:, None], f[o] * np.sqrt(w[o]), rcond=None)
            base = coef[0] + coef[1] * (t[s] - c)
            y = f[s] - base
        else:
            y = f[s] - level
        d, er = wmean(w[s], y)
        out.append(dict(epoch=k, centre=c, n=int(s.sum()), depth=d, err=er))
    return out


def fit_centres(t, f, e, P, t0, dur, search=None, step=2 / 1440):
    """Per-epoch centre that maximises the box depth within +-search of t0 + k P."""
    search = search if search is not None else dur / 2
    w = 1 / e**2
    level = np.median(f)
    res = {}
    k0 = int(np.floor((t[0] - t0) / P)) - 1; k1 = int(np.floor((t[-1] - t0) / P)) + 1
    for k in range(k0, k1 + 1):
        c0 = t0 + k * P
        near = np.abs(t - c0) < search + dur
        if near.sum() < 10:
            continue
        tt, ff, ww = t[near], f[near], w[near]
        best = (-np.inf, c0)
        for c in np.arange(c0 - search, c0 + search + step / 2, step):
            s = np.abs(tt - c) < dur / 2
            if s.sum() < 0.5 * dur / (2 / 1440):
                continue
            d = -(ww[s] * (ff[s] - level)).sum() / ww[s].sum()
            if d > best[0]:
                best = (d, c)
        res[k] = best[1]
    return res


def parity_stats(ev):
    """Odd/even means of per-event depths. Returns dict of candidate statistics."""
    if not ev:
        return None
    d = np.array([x['depth'] for x in ev]); er = np.array([x['err'] for x in ev])
    par = np.array([x['epoch'] % 2 for x in ev])
    out = dict(n_events=len(ev), n_odd=int((par == 1).sum()), n_even=int((par == 0).sum()))
    w = 1 / er**2
    out['chi2_all'] = float((((d - (w * d).sum() / w.sum()) / er) ** 2).sum() / max(len(d) - 1, 1))
    out['depths'] = d.tolist(); out['errs'] = er.tolist(); out['parity'] = par.tolist()
    if out['n_odd'] == 0 or out['n_even'] == 0:
        return out
    mo = (w[par == 1] * d[par == 1]).sum() / w[par == 1].sum(); eo = 1 / np.sqrt(w[par == 1].sum())
    me = (w[par == 0] * d[par == 0]).sum() / w[par == 0].sum(); ee = 1 / np.sqrt(w[par == 0].sum())
    out.update(odd=mo, even=me, sig_white=abs(mo - me) / np.hypot(eo, ee),
               rel=abs(mo - me) / (0.5 * (mo + me)) if mo + me > 0 else np.inf)
    # error from the scatter of individual event depths about their parity mean
    resid = np.concatenate([d[par == 1] - d[par == 1].mean(), d[par == 0] - d[par == 0].mean()])
    dof = len(d) - 2
    out['dof'] = dof
    if dof >= 1:
        s2 = (resid**2).sum() / dof
        no, ne = out['n_odd'], out['n_even']
        diff = abs(d[par == 1].mean() - d[par == 0].mean())
        out['t_scatter'] = diff / np.sqrt(s2 * (1 / no + 1 / ne)) if s2 > 0 else np.inf
        # never smaller than the white error
        s2w = max(s2, np.mean(er**2))
        out['t_scatter_floor'] = diff / np.sqrt(s2w * (1 / no + 1 / ne))
        out['tcrit'] = tcrit(dof)
    return out


def candidate_stats(t, f, e, P, t0, dur, F):
    """All odd/even statistics used in the rule comparison for one signal.
    F: noise factor at the box duration (robust std of the engine box statistic on the whole curve)."""
    exp_n = dur / (2 / 1440)
    ev = per_event(t, f, e, P, t0, dur, min_pts=1)
    for x in ev: x['cover'] = x['n'] / exp_n
    st = parity_stats(ev) or {}
    out = dict(n_events=len(ev))
    if 'sig_white' not in st:
        return out
    out.update(sig_white=st['sig_white'], rel=st['rel'], sig_F=st['sig_white'] / F, chi2=st['chi2_all'])
    if 'dof' in st and st['dof'] >= 1:
        out.update(t_floor=st['t_scatter_floor'], tcrit=st['tcrit'], dof=st['dof'])
    full = [x for x in ev if x['cover'] >= 0.9]
    s2 = parity_stats(full)
    out['sig_full'] = s2.get('sig_white', 0.0) if s2 else 0.0
    out['sig_full_F'] = out['sig_full'] / F
    loo = []
    for i in range(len(ev)):
        s3 = parity_stats(ev[:i] + ev[i + 1:])
        loo.append(s3.get('sig_white', 0.0) if s3 else 0.0)
    out['sig_loo'] = min(loo) if loo else 0.0
    out['sig_loo_F'] = out['sig_loo'] / F
    return out


RULES = {
    'R0 engine: sig_white > 3': lambda s: s.get('sig_white', 0) > 3,
    'R1 sig_white / F > 3': lambda s: s.get('sig_F', 0) > 3,
    'R2 scatter-based t > t_crit(dof)': lambda s: s.get('t_floor', 0) > s.get('tcrit', np.inf),
    'R3 scatter-based t > 3': lambda s: s.get('t_floor', 0) > 3,
    'R4a sig_white > 3 and rel > 0.10': lambda s: s.get('sig_white', 0) > 3 and s.get('rel', 0) > 0.10,
    'R4b sig_white > 3 and rel > 0.20': lambda s: s.get('sig_white', 0) > 3 and s.get('rel', 0) > 0.20,
    'R5 full-coverage events only, sig > 3': lambda s: s.get('sig_full', 0) > 3,
    'R6 leave-one-out min sig > 3': lambda s: s.get('sig_loo', 0) > 3,
    'R7 full-coverage and / F > 3': lambda s: s.get('sig_full_F', 0) > 3,
    'R8 leave-one-out and / F > 3': lambda s: s.get('sig_loo_F', 0) > 3,
    'R9 / F > 3 and rel > 0.10': lambda s: s.get('sig_F', 0) > 3 and s.get('rel', 0) > 0.10,
}

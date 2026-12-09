# Writes labels.json from manual labels (by eye, one sector). Run: ../scripts/py labels.py
import json, collections, numpy as np
from plots import D, load, segments
PER = {
 1776724: ('variable', 'Smooth 0.05% sinusoidal modulation at ~1.34 d (non-box, with a weaker second harmonic); rotation/ellipsoidal/pulsation-like, no eclipse shape; bright star.'),
 2211143: ('spurious', 'Raw is dominated by slow +-0.5% trends; cleaned curve shows no dip at the 3 epochs (one at an orbit edge), 0.02% fold is noise/filter residual.'),
 24694579: ('spurious', 'Flat noise-level curve; no dip visible at the 3 epochs (2 near orbit edges), fold is noise.'),
 28047966: ('variable', 'Fast pulsator (Lomb-Scargle peak at 22.3 c/d, ~1 h); the faint 0.03% fold dip is a beat/alias of this pulsation (stable in odd/even and both orbits), not a transit; SecondaryEclipse flag is an artefact.'),
 29189037: ('eclipsing_binary', 'Deep 16% primary eclipses every 9.90 d (2038.16, 2048.06 at orbit edge, 2057.96) and 12% flat-bottomed secondaries at 2044.89, 2054.79 (phase ~0.68, eccentric); textbook EB, TooDeep flagged.'),
 29778225: ('variable', 'Large (~0.5%) multi-periodic pulsation/rotation modulation (~1.4 d and harmonics, evolving shape); no eclipses; the fold is a smooth wave.'),
 30113151: ('unclear', 'Smooth rounded 0.06% dip lasting ~0.25 d each 1.37 d, same in odd/even and both orbits, no secondary; but too long for a planet transit at this period, shape not box-like, and Lomb-Scargle shows power at P and P/2 (could be low-amplitude rotation/ellipsoidal modulation). Not settled by eye.'),
 30504485: ('spurious', 'Tmag 2.46 saturated star; only 2 events (2042.7, 2055.16, i.e. 2P apart, odd epochs only; even-epoch fold flat), each 0.2-0.4 d after a momentum dump (bit-32 at 2042.3 and 2054.9-2055.0, bit-128 flags nearby); instrumental pointing/dump response.'),
 30631031: ('variable', 'Delta-Scuti-like pulsator (Lomb-Scargle peak 11.88 c/d, ~0.1% amplitude); the fold at P=0.589 d just samples a near-commensurate pulsation; VShaped flag is an artefact.'),
}
EB_STARS = {t for t, (l, _) in PER.items() if l == 'eclipsing_binary'}
BADFLAGS = {'OddEvenMismatch', 'SecondaryEclipse', 'VShaped', 'TooDeep'}
DIPL = {
 (2372796, 2059.96): ('instrumental', 'PDCSAP-only V-shaped 0.5% minimum; SAP_FLUX is smooth with no dip there and SAP_BKG is high (1.6x) and rising; looks like a cotrending/scattered-light artefact; moderate confidence.'),
 (29260474, 2041.18): ('instrumental', 'Tiny 0.03% dip, in SAP too, coincident with a sharp SAP_BKG bump at 2041.19 followed by a +0.05% step/bump; scattered-light/background glitch.'),
 (30110465, 2037.11): ('instrumental', 'Tail of the orbit-start ramp left by the 1-d filter (0.007% dip, ~0.8 d from the start); no real dip in PDCSAP or SAP.'),
 (30110465, 2057.84): ('unclear', '0.007% dip, nothing visible in the zoom, below the red-noise level (F=1.6); SAP_BKG rising but with no feature.'),
 (30504485, 2042.70): ('instrumental', '0.4 d after a momentum dump (bit 32 at 2042.3, bit-128 at 2042.32); Tmag 2.46 saturated star, scatter grows after the dump.'),
 (30504485, 2055.16): ('instrumental', '0.1-0.2 d after momentum dumps at 2054.9-2055.0 (bit 32/128 flags); scatter grows around the event.'),
}
dips = []; cache = {}
for s in D:
    for d in s['dips']:
        tic = s['tic']; t0 = d['t0_btjd']
        if tic not in cache: cache[tic] = segments(load(tic)['t'])
        edge = min(min(abs(t0 - a), abs(t0 - b)) for a, b in cache[tic])
        if tic in EB_STARS:
            lab, why = 'part_of_eclipse', ('secondary eclipse' if not d['matches_periodic'] and abs(t0 - 2038.16) > .2 and abs(t0 - 2057.96) > .2 else 'eclipse') + ' of the EB (the 2038.06 dip is the ingress/egress part of the primary)'
        else:
            k = [kk for kk in DIPL if kk[0] == tic and abs(kk[1] - t0) < 0.05][0]; lab, why = DIPL[k]
        dips.append(dict(tic=tic, t0_btjd=round(t0, 4), label=lab, edge_dist_d=round(float(edge), 3), depth=round(d['depth'], 6), snr=round(d['snr'], 1), matches_periodic=d['matches_periodic'], reason=why))
raw = json.load(open('clusters_raw.json'))
# 2-star near-coincidences at 0.2 d, for the report only
ev = sorted((d['t0_btjd'], s['tic']) for s in D for d in s['dips'])
near = [(round(a[0], 3), a[1], round(b[0], 3), b[1]) for a, b in zip(ev, ev[1:]) if b[0] - a[0] <= 0.2 and a[1] != b[1]]
extra = {
 25132314: dict(kind='pulsator (gamma Dor-like, multi-frequency)', noise_factor=18.7, note='Coherent ~0.2% semi-amplitude oscillation at ~1.4 d with beating (amplitude modulation across the sector); smooth, not box-shaped.'),
 25117240: dict(kind='pulsator (gamma Dor-like, multi-frequency)', noise_factor=12.5, note='~0.2-0.3% oscillation at ~1 d with strong beating; amplitude rises at the end of orbit 2.'),
 25080435: dict(kind='pulsator / rotation-like, nearly periodic', noise_factor=11.6, note='Quasi-sinusoidal ~0.25% at ~1.4 d, fairly stable amplitude with a weaker second component.'),
 29762078: dict(kind='pulsator (gamma Dor-like, multi-frequency)', noise_factor=9.1, note='Irregular beating of two or more ~1-1.5 d frequencies, 0.1-0.4% amplitude.'),
}
out = dict(periodic=[dict(tic=t, label=l, reason=r) for t, (l, r) in PER.items()], dips=dips, clusters=raw, near_coincidences_0p2d=near, extra_stars=extra)
json.dump(out, open('labels.json', 'w'), indent=1)
P = {s['tic']: s['periodic'] for s in D if s['periodic']}
labs = collections.defaultdict(list)
for t, (l, _) in PER.items(): labs[l].append(t)
print('periodic by label', {l: len(v) for l, v in labs.items()})
for l, v in labs.items(): print('  ', l, 'with binary flag', sum(bool(BADFLAGS & set(P[t]['flags'])) for t in v), 'of', len(v))
print('dips by label', collections.Counter(d['label'] for d in dips), 'total', len(dips))
print('planet-candidate view (no binary flag):', [(t, PER[t][0]) for t in PER if not (BADFLAGS & set(P[t]['flags']))])
print('clusters >=2 stars within 0.1 d:', len(raw), 'near 0.2 d:', near)
for d in dips: print(d['tic'], d['t0_btjd'], d['edge_dist_d'], d['label'])

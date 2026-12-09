# Writes labels.json from manual periodic labels + rules for dips. Run: ../scripts/py labels.py
import json, collections, numpy as np
from plots import D, load, segments
PER = {
 7849727: ('eclipsing_binary', 'Continuous deep (22%) V/U eclipses every ~1 d, equal depths; contact/near-contact EB (true period possibly 2x, odd/even equal).'),
 7902438: ('variable', 'Smooth ~0.5% multi-periodic modulation (pulsator-like) folded; no eclipses.'),
 10236432: ('spurious', 'Only one 0.1% dip visible (1702.7); other epochs fall in gaps or at the 1697.4 systematic; fold is noise.'),
 10891640: ('eclipsing_binary', 'Three clear ~8% eclipses ~0.4 d wide at 1685.1, 1703.5, 1709.7 (spacing 3x/1x 6.17 d) plus a partial at the 1697.4 orbit edge, on top of ~2% pulsation; moderate confidence.'),
 11145790: ('spurious', 'Raw has a strong trend and ramps; cleaned fold is flat, signal driven by edges/outliers.'),
 12029932: ('eclipsing_binary', 'Repeated 6-20% eclipses every 5.28 d with strong out-of-eclipse (ellipsoidal/spot) modulation; engine raised NO flag.'),
 12339621: ('spurious', 'Bright star, 0.05% dip not visible in the cleaned curve; fold is noise.'),
 12494582: ('eclipsing_binary', 'Deep (26%) eclipses every 0.83 d with flat secondary level (alternate eclipses), classic EB.'),
 12672792: ('eclipsing_binary', 'Deep alternating primary/secondary eclipses (true P ~4.2 d), clear in raw curve.'),
 13017011: ('variable', 'Smooth sinusoidal 1% modulation at ~0.64 d (unequal minima = ellipsoidal/rotation/pulsation); no eclipses, bright star.'),
 13118768: ('spurious', 'Raw ramp and wiggles of 0.5%; n=2 transits near gaps, fold driven by one event.'),
 13123877: ('variable', 'Smooth 5% rotational/pulsation modulation (P~2.5 d); the "transits" are residuals of the 1-d median filter.'),
 13252446: ('spurious', 'Slow variability residuals of the filter at orbit edges; n=2, NearGaps.'),
 13325866: ('spurious', 'Bright star; noisy start of orbit 2 (1697.4-1699), fold is noise at 0.1%.'),
 13869331: ('spurious', 'Dips are at orbit edges (1697.4, 1710.1) where the median filter bends; fold is noise.'),
 13968858: ('eclipsing_binary', 'Deep (40%) alternating eclipses every 1.74 d, secondary at different depth.'),
 14207118: ('eclipsing_binary', 'Deep narrow eclipses every 2.7 d with flat-bottomed secondary and ellipsoidal modulation.'),
}
EB_STARS = {t for t, (l, _) in PER.items() if l == 'eclipsing_binary'}
BADFLAGS = {'OddEvenMismatch', 'SecondaryEclipse', 'VShaped', 'TooDeep'}
# 10891640: dip at 1697.56 is the partial eclipse at the orbit edge, per ephemeris
raw = json.load(open('clusters_raw.json'))
CL_NOTE = {
 1683.433: ('instrumental', 'orbit start (0.07 d from edge); filter edge effect, no BKG rise'),
 1684.045: ('coincident_eclipses', 'two EBs (12494582, 12672792) both have real eclipses here; chance coincidence, not instrumental'),
 1690.712: ('instrumental', 'orbit end (0.065 d from edge); SAP_BKG at 1.3-1.5x median and rising'),
 1696.289: ('instrumental', 'orbit end (0.10 d from edge), SAP_BKG falling to floor'),
 1697.403: ('instrumental', 'orbit start (0.055 d from edge)'),
 1698.193: ('coincident_eclipses', 'two EBs (12494582, 14207118) have real eclipses here; 11627579 small mid-orbit dip'),
 1700.929: ('coincident_eclipses', 'two EBs (12672792, 14207118) have real eclipses here; mid-orbit, no BKG feature'),
 1708.289: ('instrumental', 'orbit start (0.09 d from edge); SAP_BKG 1.3x median and falling'),
 1709.708: ('mixed', '10891640 = real eclipse (EB), 13252446 = variability minimum; not instrumental'),
 1710.133: ('instrumental', 'end of sector/orbit (0.07 d from edge); BKG ratio 0.6'),
}
for c in raw: c['verdict'], c['note'] = CL_NOTE[round(c['t_center'], 3)]
dips = []; cache = {}
for s in D:
    for d in s['dips']:
        tic = s['tic']; t0 = d['t0_btjd']
        if tic not in cache: cache[tic] = segments(load(tic)['t'])
        edge = min(min(abs(t0 - a), abs(t0 - b)) for a, b in cache[tic])
        inclu = any(abs(t0 - c['t_center']) < 0.15 and tic in c['stars'] and c['verdict'] == 'instrumental' for c in raw)
        if tic in EB_STARS:
            lab = 'part_of_eclipse'
        elif inclu or edge < 0.15:
            lab = 'instrumental'
        elif tic == 13325866:
            lab = 'unclear'
        else:
            lab = 'stellar_variability'
        dips.append(dict(tic=tic, t0_btjd=round(t0, 4), label=lab, edge_dist_d=round(float(edge), 3)))
extra = {
 7584049: dict(kind='pulsator (gamma Dor-like, beating multi-frequency)', note='Quasi-sinusoidal ~0.5% semi-amplitude at ~0.89 d with strong amplitude modulation (beating of two close frequencies); folding at 2P shows no alternating eclipses, so not a contact binary. Not box-shaped, coherent at hour timescales.'),
 7694175: dict(kind='pulsator (gamma Dor-like, beating multi-frequency)', note='Same kind of multi-periodic ~0.5-1% modulation with periods ~0.8-1 d; SAP_BKG is the usual orbit-shaped scattered light, not the origin.'),
}
out = dict(periodic=[dict(tic=t, label=l, reason=r) for t, (l, r) in PER.items()], dips=dips, clusters=raw, extra_stars=extra)
json.dump(out, open('labels.json', 'w'), indent=1)
P = {s['tic']: s['periodic'] for s in D if s['periodic']}
print('periodic by label', collections.Counter(l for l, _ in PER.values()))
eb = [t for t in EB_STARS]; fl = [t for t in eb if BADFLAGS & set(P[t]['flags'])]
print('EB', len(eb), 'with engine binary flag', len(fl), 'without', [t for t in eb if t not in fl])
print('dips by label', collections.Counter(d['label'] for d in dips), 'total', len(dips))
nb = sorted({d['tic'] for d in dips if d['label'] != 'part_of_eclipse'})
print('stars with >=1 non-eclipse dip', len(nb), nb)
print('stars with dips', len({d['tic'] for d in dips}), 'all-eclipse stars', sorted({d['tic'] for d in dips} - set(nb)))
print([ (d['tic'],d['t0_btjd'],d['label']) for d in dips if d['label']=='unclear' or (d['label']=='stellar_variability')])

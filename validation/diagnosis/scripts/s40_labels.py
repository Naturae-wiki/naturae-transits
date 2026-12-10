# By-eye labels for the engine 0.5 held-out run (written after the verdict; the verdict does not use them).
# Writes validation/diagnosis/field-s40/labels.json and prints the counts. Run: ./py s40_labels.py
import collections, json
from s40_lib import OUT, BADFLAGS, results

F = results('field-s40'); PD = results('planets-d'); BB = results('binaries-b')

# 1a. Sector 40 field, periodic signals
PER = {
 7720507: ('eclipsing_binary', '15% primary and 4.5% secondary at phase 0.5 every 1.577 d, with reflection/ellipsoidal hump between eclipses; textbook EB.'),
 7849727: ('eclipsing_binary', 'Near-contact EB: 22% and 21% eclipses alternating every 0.994 d (true P = 1.987 d), continuous ellipsoidal light curve; same star labelled EB in sector 14.'),
 7854182: ('eclipsing_binary', '39% primary and 10% secondary at phase 0.5 every 0.866 d, ellipsoidal out of eclipse; textbook EB.'),
 10490229: ('variable', 'Delta Scuti pulsator (F star, 7400 K; many modes at 13-30 c/d, strongest 18.5 c/d, ~0.2% amplitude). The 0.756-d fold just samples the beating; no eclipse. Flags (SecondaryEclipse, VShaped) are right to reject it but it is not a binary.'),
 10363353: ('instrumental', 'One-day systematic, not astrophysical. The 100-ppm dip follows the 1-d pattern of the sector-40 background (folded shapes match; phase 150 vs 157 deg; flux tracks the high-passed SAP_BKG with coefficient 0.22, other stars ~0). Host is an M giant (3500 K, R ~ 110 Rsun): an orbit of 1 d would lie inside the star. The background pattern (same phase on all 100 field stars) is common to the sector; two other M giants on the same CCD (10474531, 10581417) show the same coupling, unreported.'),
}
# 1b. Dips (13 on 4 stars)
DIPS_EB = {7720507, 7854182}
DIPL = {
 (7584971, 2397.52): ('instrumental', 'Ramp into the flux step at the momentum dump at 2397.567 (quality bits 4/32 there, bit 128 before); the 1-d filter turns the step into a dip. Same time as the two dips of 10474531 (other CCD).'),
 (10474531, 2397.38): ('instrumental', 'Slow decline before the +0.4% PDCSAP step at the momentum dump at 2397.567; filter residual of the step. M giant, bright (Tmag 5.5).'),
 (10474531, 2397.49): ('instrumental', 'Same event as 2397.38 (overlapping window): step at the 2397.567 momentum dump.'),
}
# 1c. Periodic-variable labels
VAR = {
 10126300: ('variable', 'Multi-periodic gamma Dor-like pulsator (F star, 6900 K): beating modes at 0.42-2.5 c/d, strongest 0.60 c/d (1.665 d, close to the labelled 1.683 d), ~0.1% amplitude.'),
 10469316: ('variable', 'One coherent sinusoid at 1.673 c/d (P = 0.598 d, half the labelled 1.194 d), ~0.03% amplitude, stable over the sector (F star, 6800 K); single-mode gamma Dor or rotation, cannot tell which.'),
 10589360: ('variable', 'Not periodic at 5.96 d: K giant (4950 K, R ~ 10 Rsun) with stochastic variability, power spread over 1-4 c/d (solar-like oscillations / granulation of a giant) plus slow trends; odd and even folds disagree.'),
}
# 2. Planets D
PFLAG = {
 306955329: ('false_flag', 'Real 6.37-d transit (~2 ppt, ~4 h, 4 events) on a delta Scuti host (5.27 c/d, ~1 ppt). The pulsation is not removed by the 1-d filter and distorts the folded shape; VShaped (1.38) comes from that, not from a grazing geometry.'),
 358516596: ('false_flag', 'Real 1.2-1.5% transit, 8 events, on a pulsating host (5.08 c/d, ~0.3%). Engine period 3.2503 d vs catalogue 3.2440 d: 1.2 h of drift over the sector smears the fold into a V; the pulsation adds to it. Individual transits are U-shaped.'),
 381856447: ('understandable', 'Genuinely V-shaped: 1% deep, ~1.2 h total, no flat bottom at 2-min sampling, short for P = 1.77 d (high impact parameter). No secondary, odd = even. The flag is a fair reading of the shape.'),
 354619337: ('real_secondary', 'Flat-bottomed 0.7% transit every 2.149 d and a ~200-ppm occultation at phase 0.51 with the transit duration: the dayside of a very hot Jupiter. Period and Tmag 8.1 match MASCARA-1 b (A star) from memory, not checked against a catalogue here.'),
 372264750: ('unclear', 'Clean 0.5% U-shaped transit; SecondaryEclipse comes from secondary-anywhere: a recurring ~250-ppm, ~2-h dip at phase 0.36, in most of the 11 events (~3 sigma each), not at phase 0.5. Too off-phase for a circular hot-Jupiter occultation; could be an eccentric or blended companion at the same period. Real feature, origin not settled.'),
}
PMISS = {
 296739893: ('visible', 'Clearly visible: 3 transits of ~2950 ppm (catalogue 2926), ~1 h long, at 1523.105, 1528.203, 1538.401, plus a fourth on the orbit-start ramp at 1518.01; one falls in the mid-sector gap. The engine reported 3 single dips but no periodic signal.', 3),
 363548415: ('marginal', 'Best box at catalogue P: ~2500 ppm, 2 h, rough white snr 8 over 4 epochs (2528.17, 2534.94, 2541.71, 2548.48); individual events not convincing in a noisy curve (4.7 ppt per point). Data can hold 2-4 transits depending on the epoch.', 4),
 366411016: ('not_visible', 'Nothing at the catalogue depth (1700 ppm): best box at catalogue P is ~1000 ppm, 6 h, snr 5.8 (noise level). 2-3 transits fit in the data depending on the epoch.', 3),
 388811663: ('not_visible', 'Nothing convincing: best box ~1500 ppm, 1.5 h, snr 5.0 with only 2 epochs in the data (2452.07, 2461.86; the third falls past the end). 1-3 transits fit depending on the epoch.', 2),
}
# 3. Binaries B, right period, no flag
BIN = {
 10048801: ('blended_eb', 'none in one sector (stellar density would)', '0.09% flat 3-h dip every 3.70 d, odd = even, on a K giant (4950 K, R ~ 10.6 Rsun) with oscillation/granulation noise. A 3-h event at 3.7 d cannot come from that giant (the orbit would be about its radius): diluted eclipses of another star. Phase 0.5 sits ~110-140 ppm low (about 5 sigma white, 0.9 after the noise factor).'),
 11561667: ('planet-like', 'none in one sector', '3.2% flat-bottomed 2-h dip every 3.09 d on a faint (Tmag 14.9) K dwarf, odd = even; point scatter 2.7% hides any secondary below ~0.5%. Looks like a hot Jupiter.'),
 13349647: ('planet-like', 'ellipsoidal variation (marginal)', '1.6% U-shaped 1.3-h dip every 1.54 d on a G dwarf, odd = even, no secondary. Out of eclipse a cos(4 pi phase) term of 160-290 ppm (3.5-6 sigma, raw vs cleaned): ellipsoidal from a stellar-mass companion, far above what a planet gives. Otherwise identical to a hot Jupiter.'),
 13840107: ('eclipsing_binary', 'shallow secondary just under threshold', '3% eclipse every 2.77 d on a flaring, spotted M dwarf (3400 K). A broad ~0.35% dip at phase 0.5, visible in the fold (about 9 sigma white) but 1.9 after the noise factor of 6. Odd 3.4% / even 2.9%. A secondary test with rotation removed locally would catch it.'),
 14091704: ('planet-like', 'V shape just under threshold', '0.14% V-shaped 1-h dip every 0.765 d on an F star (R ~ 1.65 Rsun), 32 events, odd = even, no secondary, no modulation. shape_ratio 1.28 against a threshold of 1.3; 1 h is short for a central transit there, so grazing or diluted.'),
 14614418: ('planet-like', 'none in one sector', '2% flat-bottomed 1.3-h dip every 0.838 d on a faint (Tmag 13.4) G dwarf, odd = even; phase 0.5 consistent with flat (raw -180 +- 310 ppm), no ellipsoidal signal above 150 ppm. Indistinguishable from an ultra-short-period hot Jupiter in one sector.'),
}

out = dict(
    note='By-eye classification after the engine 0.5 verdict; informative only, the verdict does not depend on it. Plots in this folder.',
    badflags=sorted(BADFLAGS),
    field_periodic=[dict(tic=t, label=l, reason=r, flags=F[t]['periodic']['flags'], period_days=F[t]['periodic']['period_days'],
                         likely_eclipsing_binary=bool(BADFLAGS & set(F[t]['periodic']['flags'])), plot=f'periodic_{t}.png') for t, (l, r) in PER.items()],
    field_dips=[], field_variable=[dict(tic=t, label=l, reason=r, labelled_period_days=F[t]['variable']['period_days'], plot=f'variable_{t}.png') for t, (l, r) in VAR.items()],
    planets_d_flagged=[dict(tic=t, verdict=l, reason=r, flags=PD[t]['signal']['flags'], plot=f'planet_{t}.png') for t, (l, r) in PFLAG.items()],
    planets_d_missed=[dict(tic=t, verdict=l, reason=r, epochs_in_data_at_best_phase=n, plot=f'planet_{t}.png', epochs_plot=f'planet_{t}_epochs.png',
                           note='catalogue epoch not available locally (no download); epochs are those of the best box at the catalogue period')
                      for t, (l, r, n) in PMISS.items()],
    binaries_b_unflagged=[dict(tic=t, looks_like=l, would_catch=w, description=d, plot=f'binary_{t}.png') for t, (l, w, d) in BIN.items()],
)
for tic, s in F.items():
    for d in s['dips']:
        if tic in DIPS_EB:
            lab, why = 'part_of_eclipse', f"primary eclipse of the EB ({d['depth']:.3f} deep), matches the periodic signal"
        else:
            k = [kk for kk in DIPL if kk[0] == tic and abs(kk[1] - d['t0_btjd']) < 0.03][0]; lab, why = DIPL[k]
        out['field_dips'].append(dict(tic=tic, t0_btjd=round(d['t0_btjd'], 3), depth=round(d['depth'], 5), snr=round(d['snr'], 1),
                                      matches_periodic=d['matches_periodic'], label=lab, reason=why))
json.dump(out, open(f'{OUT}/labels.json', 'w'), indent=1)
C = collections.Counter
print('field periodic', C(x['label'] for x in out['field_periodic']))
print('  unflagged:', [(x['tic'], x['label']) for x in out['field_periodic'] if not x['likely_eclipsing_binary']])
print('field dips', C(x['label'] for x in out['field_dips']), 'total', len(out['field_dips']))
print('field variable', C(x['label'] for x in out['field_variable']))
print('planets D flagged', C(x['verdict'] for x in out['planets_d_flagged']))
print('planets D missed', C(x['verdict'] for x in out['planets_d_missed']))
print('binaries B', C(x['would_catch'] for x in out['binaries_b_unflagged']))

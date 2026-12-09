"""Choice of detection_noise x vetting_noise and of variable_snr_min for
engine 0.4, by the rules fixed in
docs/superpowers/specs/2026-12-09-engine-0.4-binaries-and-variables-design.md
(section "Modifiche al motore", points 1 and 2).

Sector 40 is held out: the seven rows of planets A/B/C in sector 40 were
left out of every run (same 293 planets for every combination). The lists
used are copies of validation/targets/*.csv without those rows, under
BASE/targets/.

Inputs (BASE defaults to /tmp/choice-0.4):

Part (a), for each combination D-V under BASE/D-V/, all made with
`--params BASE/D-V/params.json` (0.4 defaults with detection_noise = D,
vetting_noise = V and the variable label disabled, variable_snr_min = 0):
  planets.json, planets-b.json, planets-c.json   validate planets
  binaries.json                                   validate binaries
  inject.json, inject-b.json, inject-c.json       validate inject --seed 1 on
                                                  quiet.csv, quiet-b.csv, quiet-c.csv
  field-s14/<tic>.json, field-s27/<tic>.json      analyze on the sector file of
                                                  each star of field-s14.csv, field-s27.csv

Rule (a): baseline Whole-Whole (= engine 0.3). Drop a combination that, against
the baseline on the same data, has
  1. more than 3 fewer planets recovered on A, B and C together;
  2. more than 3 more recovered planets flagged as likely binaries;
  3. more non-real periodic signals without a binary flag on sectors 14 and 27
     (together). A signal takes the label of the signal of the labelled engine
     run on the same star (0.2 on sector 14, validation/results/field-s14.json;
     0.3 on sector 27, validation/results/field-s27.json) when the periods agree
     within 1 %; labels in validation/diagnosis/field-s{14,27}/labels.json.
     Non-real: labelled spurious, variable or unclear, or new;
  4. more than 5 % of the recovered periodic injections (quiet A, B and C
     together, all depths and periods) flagged as likely binaries.
Among the rest, most binaries recognised (flagged signal at P or P/2) of the 50
of binaries.csv; tie: closest to 0.3 (Whole-Whole, then fewer masks:
MaskedPrimary counts 1, MaskedBoth 2; then detection Whole first).

Part (b), with the chosen combination, for each value X of variable_snr_min
under BASE/var-X/ (params: chosen combination, variable_snr_min = X):
  planets.json, planets-b.json, planets-c.json, binaries.json
  field-s1/<tic>.json   analyze on the sector-1 file of the 41 stars analysed
                        in validation/results/quiet-candidates.json
  field-s14/<tic>.json, field-s27/<tic>.json   as above
Rule (b): the smallest X in {30, 100, 300} for which no star of sectors 1, 14
and 27 with sector noise_factor <= 2 gets the label; none: 300.

Run: python3 validation/diagnosis/scripts/choice_0_4.py [BASE] [a|b]
"""
import json
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
BASE = sys.argv[1] if len(sys.argv) > 1 else '/tmp/choice-0.4'
PART = sys.argv[2] if len(sys.argv) > 2 else 'ab'
COMBOS = [(d, v) for d in ['Whole', 'MaskedPrimary'] for v in ['Whole', 'MaskedPrimary', 'MaskedBoth']]
VALUES = [30, 100, 300]
BINARY_FLAGS = {'OddEvenMismatch', 'SecondaryEclipse', 'VShaped', 'TooDeep'}
NON_REAL = {'spurious', 'variable', 'unclear'}
PERIOD_TOL = 0.01
PLANETS_DROP_MAX = 3
FLAGGED_RISE_MAX = 3
INJECT_FLAGGED_MAX_PERCENT = 5
QUIET_NF_MAX = 2.0
KNOWN = [('binaries', 1129452), ('s14', 7584049)]


def load(path):
    with open(path) as f:
        return json.load(f)


def name(c):
    return f'{c[0]}-{c[1]}'


def masks(c):
    return (c[0] == 'MaskedPrimary') + {'Whole': 0, 'MaskedPrimary': 1, 'MaskedBoth': 2}[c[1]]


def tics(csv_name):
    rows = [l.strip() for l in open(os.path.join(ROOT, 'validation/targets', csv_name))
            if l.strip() and not l.startswith('#')]
    return [int(r.split(',')[0]) for r in rows[1:]]


def s1_tics():
    c = load(os.path.join(ROOT, 'validation/results/quiet-candidates.json'))['candidates']
    return [x['tic'] for x in c if x['verdict'] in ('periodic_signal', 'selected')]


def flagged(sig):
    return bool(BINARY_FLAGS & set(sig['flags']))


def within(p, ref):
    return abs(p - ref) <= PERIOD_TOL * ref


# ---- labelled runs: sector 14 under 0.2, sector 27 under 0.3
def labelled(sector):
    res = load(os.path.join(ROOT, f'validation/results/field-s{sector}.json'))
    old = {s['tic']: s for s in res['stars'] if s['status'] == 'analysed'}
    lab = load(os.path.join(ROOT, f'validation/diagnosis/field-s{sector}/labels.json'))
    return old, {x['tic']: x['label'] for x in lab['periodic']}


LABELLED = {14: labelled(14), 27: labelled(27)}


def signal_label(sector, tic, sig):
    old, labels = LABELLED[sector]
    o = old[tic]['periodic']
    if o is not None and within(sig['period_days'], o['period_days']):
        return labels[tic]
    return 'new'


# ---- part (a)
def planets(d, f):
    s = load(os.path.join(BASE, d, f))['stars']
    rec = [x for x in s if x['classification'] == 'recovered']
    t = load(os.path.join(BASE, d, f))['timing']
    return dict(n=len(s), rec=len(rec), flagged=sum(1 for x in rec if x['signal']['likely_eclipsing_binary']),
                seconds=t['mean_star_analysis_seconds'], stars=s)


def binaries(d):
    out = load(os.path.join(BASE, d, 'binaries.json'))
    return out['summary'], out['stars']


def inject(d, f):
    out = load(os.path.join(BASE, d, f))
    crit = {c['name']: c for c in out['summary']['criteria']}
    pooled = crit['periodic recovery, depth >= 1000 ppm and period <= 7 d']
    rec = [t for t in out['trials'] if t['kind'] == 'periodic' and t['recovered']]
    return dict(pooled=(pooled['numerator'], pooled['denominator']), rec=len(rec),
                flagged=sum(1 for t in rec if t['run']['signal']['likely_eclipsing_binary']))


def field(d, sector):
    out = dict(periodic=0, unflagged=0, nonreal_unflagged=0, labels={}, unflagged_list=[])
    for tic in tics(f'field-s{sector}.csv'):
        r = load(os.path.join(BASE, d, f'field-s{sector}', f'{tic}.json'))
        assert r['tic'] == tic and len(r['sectors']) == 1 and r['sectors'][0]['sector'] == sector
        assert r['sectors'][0]['status'] == 'Analysed', tic
        for sig in r['periodic']:
            out['periodic'] += 1
            lab = signal_label(sector, tic, sig)
            key = lab + ('' if not flagged(sig) else ' (flagged)')
            out['labels'][key] = out['labels'].get(key, 0) + 1
            if not flagged(sig):
                out['unflagged'] += 1
                if lab in NON_REAL or lab == 'new':
                    out['nonreal_unflagged'] += 1
                    out['unflagged_list'].append(f"{tic} {lab} P={sig['period_days']:.3f}")
    return out


def part_a():
    rows = {}
    for c in COMBOS:
        d = name(c)
        pl = [planets(d, f) for f in ('planets.json', 'planets-b.json', 'planets-c.json')]
        bsum, bstars = binaries(d)
        inj = [inject(d, f) for f in ('inject.json', 'inject-b.json', 'inject-c.json')]
        rows[c] = dict(pl=pl, bsum=bsum, bstars=bstars, inj=inj, f14=field(d, 14), f27=field(d, 27))
    for r in rows.values():
        r['rec'] = sum(p['rec'] for p in r['pl'])
        r['rec_flagged'] = sum(p['flagged'] for p in r['pl'])
        r['nonreal'] = r['f14']['nonreal_unflagged'] + r['f27']['nonreal_unflagged']
        r['inj_rec'] = sum(i['rec'] for i in r['inj'])
        r['inj_flagged'] = sum(i['flagged'] for i in r['inj'])
        r['pooled'] = (sum(i['pooled'][0] for i in r['inj']), sum(i['pooled'][1] for i in r['inj']))
        r['recognised'] = r['bsum']['counts'].get('recognised', 0)
    base = rows[('Whole', 'Whole')]
    for r in rows.values():
        fails = []
        if r['rec'] < base['rec'] - PLANETS_DROP_MAX:
            fails.append(f"planets {r['rec']} < {base['rec']} - {PLANETS_DROP_MAX}")
        if r['rec_flagged'] > base['rec_flagged'] + FLAGGED_RISE_MAX:
            fails.append(f"flagged planets {r['rec_flagged']} > {base['rec_flagged']} + {FLAGGED_RISE_MAX}")
        if r['nonreal'] > base['nonreal']:
            fails.append(f"non-real unflagged {r['nonreal']} > {base['nonreal']}")
        if r['inj_flagged'] * 100 > INJECT_FLAGGED_MAX_PERCENT * r['inj_rec']:
            fails.append(f"flagged injections {r['inj_flagged']} / {r['inj_rec']} > 5 %")
        r['fails'] = fails

    print('# Choice of detection_noise and vetting_noise (engine 0.4)\n')
    print(f'Data: `{BASE}/<detection>-<vetting>/`, variable label disabled. '
          'Rule: design note 2026-12-09-engine-0.4, point 1. '
          'Planets A/B/C without their 7 sector-40 rows (held out): 98 + 99 + 96 = 293 stars.\n')
    heads = [f'{d} / {v}' for d, v in COMBOS]
    print('| measure | ' + ' | '.join(heads) + ' |')
    print('|---|' + '---|' * len(COMBOS))

    def line(label, f):
        print(f'| {label} | ' + ' | '.join(f(rows[c]) for c in COMBOS) + ' |')

    line('planets recovered A / B / C', lambda r: ' / '.join(str(p['rec']) for p in r['pl']))
    line(f"planets recovered, total (need >= {base['rec'] - PLANETS_DROP_MAX})", lambda r: str(r['rec']))
    line(f"recovered planets flagged, total (need <= {base['rec_flagged'] + FLAGGED_RISE_MAX})",
         lambda r: str(r['rec_flagged']))
    line('s14: periodic signals / unflagged', lambda r: f"{r['f14']['periodic']} / {r['f14']['unflagged']}")
    line('s27: periodic signals / unflagged', lambda r: f"{r['f27']['periodic']} / {r['f27']['unflagged']}")
    line('non-real unflagged, s14 + s27', lambda r: f"{r['f14']['nonreal_unflagged']} + {r['f27']['nonreal_unflagged']}")
    line(f"non-real unflagged, total (need <= {base['nonreal']})", lambda r: str(r['nonreal']))
    line('injections pooled (>= 1000 ppm, P <= 7 d), A+B+C', lambda r: '%d / %d' % r['pooled'])
    line('recovered injections flagged (need <= 5 %)',
         lambda r: f"{r['inj_flagged']} / {r['inj_rec']} ({100 * r['inj_flagged'] / max(r['inj_rec'], 1):.1f} %)")
    line('**binaries recognised (of 50)**', lambda r: f"**{r['recognised']}**")
    line('binaries: at P / at P/2', lambda r: f"{r['bsum']['recognised_at_period']} / {r['bsum']['recognised_at_half']}")
    for k in ('matched_not_flagged', 'other_period_flagged', 'other_period_not_flagged', 'no_signal', 'failed'):
        line(f'binaries: {k}', lambda r, k=k: str(r['bsum']['counts'].get(k, 0)))
    line('mean seconds per star, planets A/B/C (12 jobs; shared machine, load varied: not comparable)',
         lambda r: '%.2f' % (sum(p['seconds'] * p['n'] for p in r['pl']) / sum(p['n'] for p in r['pl'])))
    line('constraints failed', lambda r: '; '.join(r['fails']) or 'none')

    print('\n## Signals by label (sector 14 under the 0.2 labels, sector 27 under the 0.3 labels)\n')
    for c in COMBOS:
        r = rows[c]
        fmt = lambda d: ', '.join(f'{k} {d[k]}' for k in sorted(d)) or '-'
        print(f"- {name(c)}: s14 {fmt(r['f14']['labels'])}; s27 {fmt(r['f27']['labels'])}")
        print(f"  non-real unflagged: {', '.join(r['f14']['unflagged_list'] + r['f27']['unflagged_list']) or '-'}")

    print('\n## Binaries that change against Whole / Whole\n')
    base_cls = {s['tic']: s['classification'] for s in base['bstars']}
    for c in COMBOS[1:]:
        ch = [f"{s['tic']} {base_cls[s['tic']]} -> {s['classification']}"
              for s in rows[c]['bstars'] if s['classification'] != base_cls[s['tic']]]
        print(f"- {name(c)}: {'; '.join(ch) or 'none'}")

    print('\n## Planets that change against Whole / Whole\n')
    for c in COMBOS[1:]:
        ch = []
        for pb, pc in zip(base['pl'], rows[c]['pl']):
            for a, b in zip(pb['stars'], pc['stars']):
                assert a['tic'] == b['tic']
                fa = a['signal']['likely_eclipsing_binary'] if a['signal'] else None
                fb = b['signal']['likely_eclipsing_binary'] if b['signal'] else None
                if a['classification'] != b['classification'] or fa != fb:
                    ch.append(f"{a['tic']} {a['classification']}{' F' if fa else ''} -> "
                              f"{b['classification']}{' F' if fb else ''}")
        print(f"- {name(c)}: {'; '.join(ch) or 'none'}")

    print('\n## Rule\n')
    kept = [c for c in COMBOS if not rows[c]['fails']]
    for c in COMBOS:
        r = rows[c]
        print(f"- {name(c)}: {'kept' if not r['fails'] else 'dropped (' + '; '.join(r['fails']) + ')'}; "
              f"binaries recognised {r['recognised']}")
    best = max(kept, key=lambda c: (rows[c]['recognised'], c == ('Whole', 'Whole'), -masks(c), c[0] == 'Whole'))
    ties = [c for c in kept if rows[c]['recognised'] == rows[best]['recognised']]
    note = '' if len(ties) == 1 else f" (tie among {', '.join(name(t) for t in ties)}, broken towards 0.3)"
    if best == ('Whole', 'Whole'):
        print('\nNo combination other than Whole / Whole wins: the mask does not enter the engine.')
    print(f"\nChosen: detection_noise = {best[0]}, vetting_noise = {best[1]}{note}.")
    return best


# ---- part (b)
def labels_of(d, sector_dir, tic_list):
    out = []
    for tic in tic_list:
        r = load(os.path.join(BASE, d, sector_dir, f'{tic}.json'))
        nf = r['sectors'][0]['noise_factor']
        for v in r['variables']:
            out.append(dict(tic=tic, nf=nf, **v))
    return out


def part_b(chosen):
    print(f'\n# Choice of variable_snr_min (engine 0.4, {chosen[0]} / {chosen[1]})\n')
    print(f'Data: `{BASE}/var-<value>/`. Rule: design note 2026-12-09-engine-0.4, point 2.\n')
    rows = {}
    lists = [('s1', 'field-s1', s1_tics()), ('s14', 'field-s14', tics('field-s14.csv')),
             ('s27', 'field-s27', tics('field-s27.csv'))]
    for x in VALUES:
        d = f'var-{x}'
        p = load(os.path.join(BASE, d, 'planets.json'))['params']
        assert (p['detection_noise'], p['vetting_noise'], p['variable_snr_min']) == (chosen[0], chosen[1], x), p
        r = dict(fields={k: labels_of(d, sub, t) for k, sub, t in lists})
        bs = load(os.path.join(BASE, d, 'binaries.json'))
        r['bsum'], r['bstars'] = bs['summary'], bs['stars']
        r['pl'] = []
        for f in ('planets.json', 'planets-b.json', 'planets-c.json'):
            st = load(os.path.join(BASE, d, f))['stars']
            r['pl'].append([s for s in st if s['variable'] is not None])
        rows[x] = r
    print('| measure | ' + ' | '.join(f'variable_snr_min = {x}' for x in VALUES) + ' |')
    print('|---|' + '---|' * len(VALUES))

    def line(label, f):
        print(f'| {label} | ' + ' | '.join(f(rows[x]) for x in VALUES) + ' |')

    for k, _, t in lists:
        line(f'{k} ({len(t)} stars): labels / on noise factor <= 2',
             lambda r, k=k: f"{len(r['fields'][k])} / {sum(1 for v in r['fields'][k] if v['nf'] <= QUIET_NF_MAX)}")
    line('binaries identified as non-planets at P or P/2 (of 50)', lambda r: str(r['bsum']['identified_non_planet']))
    line('... of them through the variable label', lambda r: str(r['bsum']['identified_non_planet_by_variable']))
    line('binaries recognised (flagged signal, unchanged criterion)', lambda r: str(r['bsum']['counts'].get('recognised', 0)))
    line('binaries with a label at another period', lambda r: str(sum(
        1 for s in r['bstars'] if s['variable'] and s['non_planet_at_period'] is None)))
    line('planets A / B / C with a label instead of a signal',
         lambda r: ' / '.join(str(len(p)) for p in r['pl']))

    def known(r, which, tic):
        if which == 'binaries':
            s = next(s for s in r['bstars'] if s['tic'] == tic)
            v, nf = s['variable'], s['noise_factor']
            extra = f", P_cat {s['period_days']:.3f}, {s['non_planet_at_period'] or 'not identified'}"
        else:
            v = next((v for v in r['fields']['s14'] if v['tic'] == tic), None)
            nf = load(os.path.join(BASE, f'var-{VALUES[0]}', 'field-s14', f'{tic}.json'))['sectors'][0]['noise_factor']
            extra = ''
        if v is None:
            return f'no label (F {nf:.1f}{extra})'
        return f"label P {v['period_days']:.4f}, snr {v['snr_white']:.0f}, amp {v['amplitude']:.4f}, {v['n_events']} ev, F {nf:.1f}{extra}"

    for which, tic in KNOWN:
        line(f'TIC {tic} ({which})', lambda r, w=which, t=tic: known(r, w, t))

    print('\n## Labels on the field stars\n')
    for x in VALUES:
        print(f'variable_snr_min = {x}:')
        for k, _, _ in lists:
            for v in rows[x]['fields'][k]:
                print(f"- {k} TIC {v['tic']}: P {v['period_days']:.4f} d, snr {v['snr_white']:.0f}, "
                      f"amplitude {v['amplitude']:.5f}, {v['n_events']} events, sector noise factor {v['nf']:.2f}")
        print()
    print('## Labels on planets and binaries\n')
    for x in VALUES:
        print(f'variable_snr_min = {x}:')
        for name_, pl in zip(('A', 'B', 'C'), rows[x]['pl']):
            for s in pl:
                v = s['variable']
                print(f"- planets {name_} TIC {s['tic']} s{s['sector']}: P_cat {s['period_days']:.4f}, label P "
                      f"{v['period_days']:.4f}, snr {v['snr_white']:.0f}, noise factor {s['noise_factor']:.1f}")
        for s in rows[x]['bstars']:
            v = s['variable']
            if v:
                print(f"- binaries TIC {s['tic']} s{s['sector']}: P_cat {s['period_days']:.4f}, label P "
                      f"{v['period_days']:.4f}, snr {v['snr_white']:.0f}, noise factor {s['noise_factor']:.1f}, "
                      f"{s['non_planet_at_period'] or 'not at the period'}")
        print()

    print('## Rule\n')
    ok = []
    for x in VALUES:
        quiet = [v for k, _, _ in lists for v in rows[x]['fields'][k] if v['nf'] <= QUIET_NF_MAX]
        print(f"- {x}: {len(quiet)} labels on stars with noise factor <= 2"
              + (': ' + ', '.join(f"TIC {v['tic']} (F {v['nf']:.2f})" for v in quiet) if quiet else ''))
        if not quiet:
            ok.append(x)
    chosen_x = min(ok) if ok else 300
    print(f"\nChosen: variable_snr_min = {chosen_x}"
          + ('.' if ok else ' (no value satisfies the rule).'))


def main():
    chosen = part_a() if 'a' in PART else None
    if 'b' in PART:
        if chosen is None:
            chosen = tuple(load(os.path.join(BASE, f'var-{VALUES[0]}', 'planets.json'))['params'][k]
                           for k in ('detection_noise', 'vetting_noise'))
        part_b(chosen)


main()

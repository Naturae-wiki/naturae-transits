"""Choice of edge_days for engine 0.3 by the rule fixed in
docs/superpowers/specs/2026-12-09-engine-0.3-edges-and-vetting-design.md
(section "Bordi dei segmenti").

Inputs, for each value V of edge_days, under BASE/V/ (BASE defaults to
/tmp/edge-choice), all made with `--params BASE/V/params.json` (0.3 defaults
except edge_days):
  planets.json, planets-b.json   validate planets on planets.csv, planets-b.csv
  inject.json, inject-b.json     validate inject --seed 1 on quiet.csv, quiet-b.csv
  field-s14/<tic>.json           analyze on the sector-14 file of each star of
                                 validation/targets/field-s14.csv

The rule:
  1. drop a value if planets A + B recovered < 180, or if the pooled periodic
     injections (depth >= 1000 ppm, P <= 7 d, quiet A and B together) are more
     than 5 below edge_days = 0;
  2. among the rest, fewest non-real signals on sector 14: periodic signals
     labelled spurious or variable, plus dips labelled instrumental, stellar
     variability or unclear (validation/diagnosis/field-s14/labels.json). A 0.3
     periodic signal takes the label of the 0.2 signal on the same star when
     the periods agree within 1 %; a 0.3 dip takes the label of the 0.2 dip on
     the same star within 0.01 d and with the same duration. Anything else is
     new and counts as non-real;
  3. tie: the smaller value.

Run: validation/diagnosis/scripts/py validation/diagnosis/scripts/edge_choice.py [BASE]
"""
import json
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
BASE = sys.argv[1] if len(sys.argv) > 1 else '/tmp/edge-choice'
VALUES = ['0', '0.1', '0.25', '0.5']
BINARY_FLAGS = {'OddEvenMismatch', 'SecondaryEclipse', 'VShaped', 'TooDeep'}
NON_REAL_PERIODIC = {'spurious', 'variable'}
NON_REAL_DIP = {'instrumental', 'stellar_variability', 'unclear'}
PLANETS_MIN = 180
INJECT_DROP_MAX = 5
PERIOD_TOL = 0.01
DIP_TIME_TOL = 0.01
EB_TIC = 12029932


def load(path):
    with open(path) as f:
        return json.load(f)


def field_tics():
    rows = [l.strip() for l in open(os.path.join(ROOT, 'validation/targets/field-s14.csv'))
            if l.strip() and not l.startswith('#')]
    return [int(r.split(',')[0]) for r in rows[1:]]


# ---- engine 0.2 on sector 14 and the labels
OLD = {s['tic']: s for s in load(os.path.join(ROOT, 'validation/results/field-s14.json'))['stars']
       if s['status'] == 'analysed'}
LABELS = load(os.path.join(ROOT, 'validation/diagnosis/field-s14/labels.json'))
PER_LABEL = {x['tic']: x['label'] for x in LABELS['periodic']}


def old_dip_label(tic, t0):
    """Label of the 0.2 dip of `tic` at `t0` (labels hold t0 rounded to 1e-4)."""
    found = [x['label'] for x in LABELS['dips'] if x['tic'] == tic and abs(x['t0_btjd'] - t0) < 1e-4]
    if len(found) != 1:
        raise SystemExit(f'no unique label for the 0.2 dip of TIC {tic} at {t0}: {found}')
    return found[0]


def periodic_label(tic, sig):
    old = OLD[tic]['periodic']
    if old is not None and abs(sig['period_days'] - old['period_days']) <= PERIOD_TOL * old['period_days']:
        return PER_LABEL[tic]
    return 'new'


def dip_label(tic, dip):
    near = [d for d in OLD[tic]['dips']
            if abs(d['t0_btjd'] - dip['t0_btjd']) <= DIP_TIME_TOL and d['duration_days'] == dip['duration_days']]
    if not near:
        return 'new'
    best = min(near, key=lambda d: abs(d['t0_btjd'] - dip['t0_btjd']))
    return old_dip_label(tic, best['t0_btjd'])


def flagged(sig):
    return bool(BINARY_FLAGS & set(sig['flags']))


# ---- one value
def planets(v, name):
    s = load(os.path.join(BASE, v, name))['stars']
    rec = [x for x in s if x['classification'] == 'recovered']
    return len(rec), sum(1 for x in rec if x['signal']['likely_eclipsing_binary']), len(s)


def inject(v, name):
    d = load(os.path.join(BASE, v, name))
    crit = {c['name']: c for c in d['summary']['criteria']}
    pooled = crit['periodic recovery, depth >= 1000 ppm and period <= 7 d']
    single = crit['single-dip recovery, depth >= 2000 ppm']
    turned = crit['single injected dips that also give a periodic signal, all depths']
    rec_periodic = [t for t in d['trials'] if t['kind'] == 'periodic' and t['recovered']]
    rec_flagged = sum(1 for t in rec_periodic if t['run']['signal']['likely_eclipsing_binary'])
    grid = {(c['depth_ppm'], c['period_days']): (c['recovered'], c['trials']) for c in d['summary']['periodic']}
    return dict(pooled=(pooled['numerator'], pooled['denominator']),
                single=(single['numerator'], single['denominator']),
                turned=(turned['numerator'], turned['denominator']),
                rec=len(rec_periodic), rec_flagged=rec_flagged, grid=grid)


def field(v):
    out = dict(stars=0, periodic=0, periodic_unflagged=0, dips=0, dips_off_periodic=0,
               per_labels={}, dip_labels={}, eb_flagged=None)
    for tic in field_tics():
        r = load(os.path.join(BASE, v, 'field-s14', f'{tic}.json'))
        assert r['tic'] == tic and len(r['sectors']) == 1 and r['sectors'][0]['sector'] == 14
        assert r['sectors'][0]['status'] == 'Analysed', tic
        out['stars'] += 1
        for sig in r['periodic']:
            out['periodic'] += 1
            out['periodic_unflagged'] += not flagged(sig)
            lab = periodic_label(tic, sig)
            out['per_labels'][lab] = out['per_labels'].get(lab, 0) + 1
            if tic == EB_TIC:
                out['eb_flagged'] = (flagged(sig), sig['flags'], round(sig['period_days'], 3),
                                     round(sig['depth'], 4), round(sig['max_event_depth'], 4))
        for dip in r['dips']:
            out['dips'] += 1
            out['dips_off_periodic'] += not dip['matches_periodic']
            lab = dip_label(tic, dip)
            out['dip_labels'][lab] = out['dip_labels'].get(lab, 0) + 1
        if tic == EB_TIC and not r['periodic']:
            out['eb_flagged'] = 'no periodic signal'
    pl, dl = out['per_labels'], out['dip_labels']
    out['non_real_periodic'] = sum(n for k, n in pl.items() if k in NON_REAL_PERIODIC or k == 'new')
    out['non_real_dips'] = sum(n for k, n in dl.items() if k in NON_REAL_DIP or k == 'new')
    out['non_real'] = out['non_real_periodic'] + out['non_real_dips']
    return out


def fmt_labels(d):
    return ', '.join(f'{k} {d[k]}' for k in sorted(d)) or '-'


def main():
    rows = {}
    for v in VALUES:
        pa, pb = planets(v, 'planets.json'), planets(v, 'planets-b.json')
        ia, ib = inject(v, 'inject.json'), inject(v, 'inject-b.json')
        rows[v] = dict(pa=pa, pb=pb, ia=ia, ib=ib, f=field(v))

    pooled0 = rows['0']['ia']['pooled'][0] + rows['0']['ib']['pooled'][0]
    print(f'# Choice of edge_days (engine 0.3)\n')
    print(f'Data: {BASE}/<value>/. Rule: design note 2026-12-09-engine-0.3, "Bordi dei segmenti".\n')
    print('| measure | ' + ' | '.join(f'edge_days = {v}' for v in VALUES) + ' |')
    print('|---|' + '---|' * len(VALUES))

    def line(name, f):
        print(f'| {name} | ' + ' | '.join(f(rows[v]) for v in VALUES) + ' |')

    line('planets A recovered', lambda r: f"{r['pa'][0]} / {r['pa'][2]}")
    line('planets B recovered', lambda r: f"{r['pb'][0]} / {r['pb'][2]}")
    line('planets A + B recovered (need >= 180)', lambda r: f"{r['pa'][0] + r['pb'][0]}")
    line('recovered planets flagged as binaries (A, B)', lambda r: f"{r['pa'][1]}, {r['pb'][1]}")
    line('periodic injections pooled, A', lambda r: '%d / %d' % r['ia']['pooled'])
    line('periodic injections pooled, B', lambda r: '%d / %d' % r['ib']['pooled'])
    line(f'pooled A + B (need >= {pooled0 - INJECT_DROP_MAX})',
         lambda r: f"{r['ia']['pooled'][0] + r['ib']['pooled'][0]}")
    line('injected recovered and flagged as binaries (A, B)',
         lambda r: f"{r['ia']['rec_flagged']} / {r['ia']['rec']}, {r['ib']['rec_flagged']} / {r['ib']['rec']}")
    line('single dips recovered >= 2000 ppm (A, B)',
         lambda r: '%d / %d, ' % r['ia']['single'] + '%d / %d' % r['ib']['single'])
    line('single dips turned periodic (A, B)',
         lambda r: '%d / %d, ' % r['ia']['turned'] + '%d / %d' % r['ib']['turned'])
    line('s14: stars with a periodic signal', lambda r: str(r['f']['periodic']))
    line('s14: periodic signals without a binary flag', lambda r: str(r['f']['periodic_unflagged']))
    line('s14: dips', lambda r: str(r['f']['dips']))
    line('s14: dips not matching a periodic signal', lambda r: str(r['f']['dips_off_periodic']))
    line('s14: periodic signals by label', lambda r: fmt_labels(r['f']['per_labels']))
    line('s14: dips by label', lambda r: fmt_labels(r['f']['dip_labels']))
    line('s14: non-real periodic + non-real dips',
         lambda r: f"{r['f']['non_real_periodic']} + {r['f']['non_real_dips']}")
    line('**s14: non-real signals (rule)**', lambda r: f"**{r['f']['non_real']}**")
    line(f'TIC {EB_TIC} flagged (flags, P, depth, deepest event)',
         lambda r: str(r['f']['eb_flagged']).replace('|', '/'))

    print('\n## Periodic injections B, recovered / trials\n')
    depths = sorted({k[0] for k in rows['0']['ib']['grid']})
    periods = sorted({k[1] for k in rows['0']['ib']['grid']})
    for v in VALUES:
        g = rows[v]['ib']['grid']
        print(f'edge_days = {v}\n')
        print('| depth ppm | ' + ' | '.join(f'{p:g} d' for p in periods) + ' |')
        print('|---|' + '---|' * len(periods))
        for dpt in depths:
            print(f'| {dpt:g} | ' + ' | '.join('%d / %d' % g[(dpt, p)] for p in periods) + ' |')
        print()

    print('## Rule\n')
    kept = []
    for v in VALUES:
        r = rows[v]
        planets_ok = r['pa'][0] + r['pb'][0] >= PLANETS_MIN
        pooled = r['ia']['pooled'][0] + r['ib']['pooled'][0]
        inject_ok = pooled >= pooled0 - INJECT_DROP_MAX
        verdict = 'kept' if planets_ok and inject_ok else 'dropped'
        print(f"- edge_days = {v}: planets A + B {r['pa'][0] + r['pb'][0]} "
              f"({'ok' if planets_ok else 'below 180'}), pooled injections {pooled} vs {pooled0} at 0 "
              f"({'ok' if inject_ok else 'more than 5 below'}): {verdict}; non-real on s14: {r['f']['non_real']}")
        if planets_ok and inject_ok:
            kept.append(v)
    if not kept:
        print('\nNo value satisfies the constraints: edge_days = 0.')
        return
    best = min(kept, key=lambda v: (rows[v]['f']['non_real'], float(v)))
    print(f'\nChosen: edge_days = {best} (fewest non-real signals among the kept values; ties to the smaller value).')


main()

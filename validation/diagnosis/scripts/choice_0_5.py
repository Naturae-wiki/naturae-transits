"""Choice of the two engine-0.5 rules (secondary_anywhere, phase_locked) by
the acceptance rule fixed in
docs/superpowers/specs/2026-12-09-engine-0.5-secondary-anywhere-and-phase-locked-design.md
(section "Regola di accettazione sui dati già visti").

Sector 40, planets-d.csv and binaries-b.csv are held out and never read: the
lists are the copies of the engine-0.4 choice without the seven sector-40
rows of planets A/B/C (BASE/targets/).

Inputs (BASE defaults to /tmp/choice-0.5), for each combination C in
off-off, any-off, off-locked, any-locked under BASE/C/, made with
`--params BASE/C/params.json` (0.4 defaults, i.e. /tmp/choice-0.4/var-30,
plus the 0.5 parameters with the two rules switched as named):
  planets.json, planets-b.json, planets-c.json   validate planets
  binaries.json                                   validate binaries
  field-s14/<tic>.json, field-s27/<tic>.json      analyze, sector file of each star
  inject.json, inject-b.json, inject-c.json       validate inject --seed 1

Reproduction check: off-off against the engine-0.4 choice (OLD, default
/tmp/choice-0.4): var-30 for planets, binaries and fields, Whole-MaskedBoth
for the injections (that run had the variable label off; the injection
records are compared without the `variable` entries and the label count).
Every record is compared after removing the version, the parameters, the
timings and the four new signal fields (which must be null).

Rule: constraints (planets recovered >= 263; recovered planets flagged
<= 12; non-real periodic signals without a binary flag on sectors 14 + 27
<= 9, labels as in choice_0_4.py; recovered injections flagged <= 5 %);
among the combinations meeting all of them the most binaries identified as
non-planets at the catalogue period (identified_non_planet); tie: fewer
rules on. A tie between the two one-rule combinations is reported, not
broken.

Offline comparison: /tmp/bin04/features.json (b04_features.py), per signal
(binaries, planets, field, injections): Python's sec_any_loo against
secondary_anywhere_snr, mod_corr / mod_amp against phase_locked_corr /
phase_locked_amplitude, and which side of each threshold each lands on.

Run: python3 -I validation/diagnosis/scripts/choice_0_5.py [BASE] [OLD]
"""
import json
import os
import sys

ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..', '..'))
BASE = sys.argv[1] if len(sys.argv) > 1 else '/tmp/choice-0.5'
OLD = sys.argv[2] if len(sys.argv) > 2 else '/tmp/choice-0.4'
FEATURES = '/tmp/bin04/features.json'
COMBOS = ['off-off', 'any-off', 'off-locked', 'any-locked']
RULES_ON = {'off-off': 0, 'any-off': 1, 'off-locked': 1, 'any-locked': 2}
HEAD = {'off-off': 'both off', 'any-off': 'SecondaryAnywhere on', 'off-locked': 'PhaseLocked on',
        'any-locked': 'both on'}
BINARY_FLAGS = {'OddEvenMismatch', 'SecondaryEclipse', 'VShaped', 'TooDeep', 'PhaseLocked'}
NON_REAL = {'spurious', 'variable', 'unclear'}
NEW_FIELDS = ('secondary_anywhere_snr', 'secondary_anywhere_phase', 'phase_locked_corr',
              'phase_locked_amplitude')
PERIOD_TOL = 0.01
PLANETS_MIN = 263
FLAGGED_MAX = 12
NONREAL_MAX = 9
INJECT_FLAGGED_MAX_PERCENT = 5
BLIND_MIN = 40
PLANET_FILES = ('planets.json', 'planets-b.json', 'planets-c.json')
INJECT_FILES = ('inject.json', 'inject-b.json', 'inject-c.json')


def load(path):
    with open(path) as f:
        return json.load(f)


def tics(csv_name):
    rows = [l.strip() for l in open(os.path.join(BASE, 'targets', csv_name))
            if l.strip() and not l.startswith('#')]
    out = [int(r.split(',')[0]) for r in rows[1:]]
    return out


def field_tics(sector):
    return [int(t) for t, s, _ in load(os.path.join(BASE, 'files.json'))[f'field-s{sector}.csv']]


def flagged(sig):
    return bool(BINARY_FLAGS & set(sig['flags']))


def within(p, ref):
    return abs(p - ref) <= PERIOD_TOL * ref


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


# ---- reading one combination
def planets(d):
    out = []
    for f in PLANET_FILES:
        r = load(os.path.join(BASE, d, f))
        assert all(s['sector'] != 40 for s in r['stars'])
        out.append(r)
    return out


def field(d, sector):
    out = dict(periodic=0, unflagged=0, nonreal_unflagged=0, labels={}, unflagged_list=[], sigs={})
    for tic in field_tics(sector):
        r = load(os.path.join(BASE, d, f'field-s{sector}', f'{tic}.json'))
        assert r['tic'] == tic and len(r['sectors']) == 1 and r['sectors'][0]['sector'] == sector
        assert r['sectors'][0]['status'] == 'Analysed', tic
        for sig in r['periodic']:
            out['periodic'] += 1
            lab = signal_label(sector, tic, sig)
            out['sigs'][tic] = (sig, lab)
            key = lab + ('' if not flagged(sig) else ' (flagged)')
            out['labels'][key] = out['labels'].get(key, 0) + 1
            if not flagged(sig):
                out['unflagged'] += 1
                if lab in NON_REAL or lab == 'new':
                    out['nonreal_unflagged'] += 1
                    out['unflagged_list'].append(f"{tic} {lab} P={sig['period_days']:.3f}")
    return out


def inject(d):
    out = []
    for f in INJECT_FILES:
        r = load(os.path.join(BASE, d, f))
        crit = {c['name']: c for c in r['summary']['criteria']}
        pooled = crit['periodic recovery, depth >= 1000 ppm and period <= 7 d']
        rec = [t for t in r['trials'] if t['kind'] == 'periodic' and t['recovered']]
        out.append(dict(name=f[:-5], pooled=(pooled['numerator'], pooled['denominator']), rec=rec,
                        flagged=[t for t in rec if t['run']['signal']['likely_eclipsing_binary']],
                        trials=r['trials']))
    return out


def combo(d):
    pl = planets(d)
    b = load(os.path.join(BASE, d, 'binaries.json'))
    inj = inject(d)
    r = dict(pl=pl, b=b, inj=inj, f14=field(d, 14), f27=field(d, 27))
    recs = [[s for s in p['stars'] if s['classification'] == 'recovered'] for p in pl]
    r['rec_each'] = [len(x) for x in recs]
    r['rec'] = sum(r['rec_each'])
    r['rec_flagged'] = sum(1 for x in recs for s in x if s['signal']['likely_eclipsing_binary'])
    r['nonreal'] = r['f14']['nonreal_unflagged'] + r['f27']['nonreal_unflagged']
    r['inj_rec'] = sum(len(i['rec']) for i in inj)
    r['inj_flagged'] = sum(len(i['flagged']) for i in inj)
    r['pooled'] = (sum(i['pooled'][0] for i in inj), sum(i['pooled'][1] for i in inj))
    r['identified'] = b['summary']['identified_non_planet']
    n = sum(len(p['stars']) for p in pl)
    r['seconds'] = sum(p['timing']['mean_star_analysis_seconds'] * len(p['stars']) for p in pl) / n
    fails = []
    if r['rec'] < PLANETS_MIN:
        fails.append(f"planets recovered {r['rec']} < {PLANETS_MIN}")
    if r['rec_flagged'] > FLAGGED_MAX:
        fails.append(f"recovered planets flagged {r['rec_flagged']} > {FLAGGED_MAX}")
    if r['nonreal'] > NONREAL_MAX:
        fails.append(f"non-real unflagged {r['nonreal']} > {NONREAL_MAX}")
    if r['inj_flagged'] * 100 > INJECT_FLAGGED_MAX_PERCENT * r['inj_rec']:
        fails.append(f"flagged injections {r['inj_flagged']} / {r['inj_rec']} > 5 %")
    r['fails'] = fails
    return r


# ---- reproduction of 0.4
def strip(x, drop_variable=False):
    """A record without the run-dependent keys and with the new fields
    checked to be null and removed."""
    if isinstance(x, dict):
        out = {}
        for k, v in x.items():
            if k in ('algorithm', 'params', 'timing', 'analysis_seconds', 'mean_trial_seconds',
                     'seconds', 'targets', 'selection'):
                continue
            if k in NEW_FIELDS:
                assert v is None, (k, v)
                continue
            if k in ('identified_only_by_secondary_anywhere', 'identified_only_by_phase_locked',
                     'identified_only_by_0_5_rules'):
                continue
            if drop_variable and k in ('variable', 'variables', 'stars_labelled_variable'):
                continue
            out[k] = strip(v, drop_variable)
        return out
    if isinstance(x, list):
        return [strip(v, drop_variable) for v in x]
    return x


def diff(a, b, path='', out=None, limit=10):
    if out is None:
        out = []
    if len(out) >= limit:
        return out
    if isinstance(a, dict) and isinstance(b, dict):
        for k in sorted(set(a) | set(b)):
            if k not in a or k not in b:
                out.append(f'{path}.{k}: only in {"new" if k in a else "old"}')
            else:
                diff(a[k], b[k], f'{path}.{k}', out, limit)
    elif isinstance(a, list) and isinstance(b, list):
        if len(a) != len(b):
            out.append(f'{path}: length {len(a)} vs {len(b)}')
        for i, (x, y) in enumerate(zip(a, b)):
            diff(x, y, f'{path}[{i}]', out, limit)
    elif a != b:
        out.append(f'{path}: {a!r} vs {b!r}')
    return out


def summary_diff(a, b):
    """Summary keys present in both runs must agree; keys present in one
    only, and the `criteria` lists, changed with the validation code after
    the 0.4 runs (new criteria and counts) and are listed, not counted."""
    real = diff({k: v for k, v in a.items() if k in b and k != 'criteria'},
                {k: v for k, v in b.items() if k in a and k != 'criteria'}, '.summary')
    cli = sorted(set(a) ^ set(b)) + (['criteria'] if a.get('criteria') != b.get('criteria') else [])
    return real, cli


def reproduction():
    rows = []
    for f in PLANET_FILES + ('binaries.json',):
        a, b = load(os.path.join(BASE, 'off-off', f)), load(os.path.join(OLD, 'var-30', f))
        dd = diff(strip(a['stars']), strip(b['stars']), '.stars')
        real, cli = summary_diff(strip(a['summary']), strip(b['summary']))
        rows.append((f, len(a['stars']), dd + real, cli))
    for s in (14, 27):
        n, dd = 0, []
        for tic in field_tics(s):
            a = load(os.path.join(BASE, 'off-off', f'field-s{s}', f'{tic}.json'))
            b = load(os.path.join(OLD, 'var-30', f'field-s{s}', f'{tic}.json'))
            n += 1
            dd += [f'{tic}{x}' for x in diff(strip(a), strip(b))]
        rows.append((f'field-s{s}', n, dd, []))
    for f in INJECT_FILES:
        a, b = load(os.path.join(BASE, 'off-off', f)), load(os.path.join(OLD, 'Whole-MaskedBoth', f))
        dd = diff(strip(a['trials'], True), strip(b['trials'], True), '.trials')
        real, cli = summary_diff(strip(a['summary'], True), strip(b['summary'], True))
        labels = sum(1 for t in a['trials'] if t.get('run') and t['run'].get('variable'))
        rows.append((f, len(a['trials']), dd + real,
                     cli + [f'{labels} trials with a variable label (the 0.4 injection run had the label off; '
                            'not compared)']))
    return rows


# ---- offline features
def offline(rows):
    if not os.path.exists(FEATURES):
        return None
    F = load(FEATURES)
    both = rows['any-locked']
    rust = {}
    for s in both['b']['stars']:
        if s['signal']:
            rust[f"bin:{s['tic']}"] = s['signal']
    for lab, p in zip('ABC', both['pl']):
        for s in p['stars']:
            if s['classification'] == 'recovered':
                rust[f"pl{lab}:{s['tic']}"] = s['signal']
    for sec in (14, 27):
        for tic, (sig, _) in both[f'f{sec}']['sigs'].items():
            rust[f'field-s{sec}:{tic}'] = sig
    for i in both['inj']:
        for t in i['rec']:
            rust[f"{i['name']}:{t['tic']}:{t['index']}"] = t['run']['signal']
    return F, rust


def main():
    rows = {c: combo(c) for c in COMBOS}
    base = rows['off-off']

    print('# Choice of the engine 0.5 rules (secondary_anywhere, phase_locked)\n')
    print(f'Data: `{BASE}/<combination>/`, binary `{BASE}/naturae-transits-0.5`. Rule: design note '
          '2026-12-09-engine-0.5, section "Regola di accettazione sui dati già visti". Other parameters: '
          'the 0.4 defaults (`detection_noise` Whole, `vetting_noise` MaskedBoth, `variable_snr_min` 30). '
          'Planets A/B/C without their 7 sector-40 rows (held out): 98 + 99 + 96 = 293 stars.\n')

    print('## Reproduction of engine 0.4 (both rules off)\n')
    print(f'Off/off against `{OLD}/var-30` (planets, binaries, fields) and `{OLD}/Whole-MaskedBoth` '
          '(injections), every record compared after removing version, parameters, timings and the new '
          'fields (checked to be null).\n')
    print('| file | records | differences | not compared (validation code changed after the 0.4 runs) |')
    print('|---|---|---|---|')
    total = 0
    for f, n, dd, cli in reproduction():
        total += len(dd)
        print(f"| {f} | {n} | {len(dd)}{': ' + '; '.join(dd[:5]) if dd else ''} | {', '.join(map(str, cli)) or '-'} |")
    print(f'\nDifferences in all: {total}.\n')

    print('## Table\n')
    print('| measure | ' + ' | '.join(HEAD[c] for c in COMBOS) + ' |')
    print('|---|' + '---|' * len(COMBOS))

    def line(label, f):
        print(f'| {label} | ' + ' | '.join(f(rows[c]) for c in COMBOS) + ' |')

    line('planets recovered A / B / C', lambda r: ' / '.join(map(str, r['rec_each'])))
    line(f'planets recovered, total (need >= {PLANETS_MIN})', lambda r: str(r['rec']))
    line(f'recovered planets flagged, total (need <= {FLAGGED_MAX})', lambda r: str(r['rec_flagged']))
    line('s14: periodic signals / unflagged', lambda r: f"{r['f14']['periodic']} / {r['f14']['unflagged']}")
    line('s27: periodic signals / unflagged', lambda r: f"{r['f27']['periodic']} / {r['f27']['unflagged']}")
    line('non-real unflagged, s14 + s27', lambda r: f"{r['f14']['nonreal_unflagged']} + {r['f27']['nonreal_unflagged']}")
    line(f'non-real unflagged, total (need <= {NONREAL_MAX})', lambda r: str(r['nonreal']))
    line('injections pooled (>= 1000 ppm, P <= 7 d), A+B+C', lambda r: '%d / %d' % r['pooled'])
    line('recovered injections flagged (need <= 5 %)',
         lambda r: f"{r['inj_flagged']} / {r['inj_rec']} ({100 * r['inj_flagged'] / max(r['inj_rec'], 1):.1f} %)")
    line('**binaries identified as non-planets (of 50)**', lambda r: f"**{r['identified']}**")
    line('binaries recognised (flagged signal at P or P/2, information)', lambda r: str(r['b']['summary']['recognised']))
    line('binaries identified only through SecondaryAnywhere / PhaseLocked / either (information)',
         lambda r: '{} / {} / {}'.format(*(r['b']['summary'][k] for k in (
             'identified_only_by_secondary_anywhere', 'identified_only_by_phase_locked',
             'identified_only_by_0_5_rules'))))
    for k in ('matched_not_flagged', 'other_period_flagged', 'other_period_not_flagged', 'no_signal', 'failed'):
        line(f'binaries: {k}', lambda r, k=k: str(r['b']['summary']['counts'].get(k, 0)))
    line('mean seconds per star, planets A/B/C (8 jobs, shared machine)', lambda r: '%.2f' % r['seconds'])
    line('constraints failed', lambda r: '; '.join(r['fails']) or 'none')

    print('\n## Signals by label (sector 14 under the 0.2 labels, sector 27 under the 0.3 labels)\n')
    for c in COMBOS:
        r = rows[c]
        fmt = lambda d: ', '.join(f'{k} {d[k]}' for k in sorted(d)) or '-'
        print(f"- {HEAD[c]}: s14 {fmt(r['f14']['labels'])}; s27 {fmt(r['f27']['labels'])}")
        print(f"  non-real unflagged: {', '.join(r['f14']['unflagged_list'] + r['f27']['unflagged_list']) or '-'}")

    print('\n## What changes against both off\n')
    bstars = {s['tic']: s for s in base['b']['stars']}

    def sigdesc(s):
        g = s['signal'] if 'signal' in s else s
        if not g:
            return 'no signal'
        a = g.get('secondary_anywhere_snr')
        return (f"P {g['period_days']:.4f}, flags {','.join(g['flags']) or '-'}, sec_any "
                f"{'-' if a is None else f'{a:.2f} at {g['secondary_anywhere_phase']:.3f}'}, corr "
                f"{'-' if g.get('phase_locked_corr') is None else f'{g['phase_locked_corr']:.2f}'}, amp/depth "
                f"{'-' if g.get('phase_locked_amplitude') is None else f'{g['phase_locked_amplitude'] / g['depth']:.2f}'}")

    for c in COMBOS[1:]:
        r = rows[c]
        print(f'### {HEAD[c]}\n')
        ch = []
        for s in r['b']['stars']:
            o = bstars[s['tic']]
            if (s['non_planet_at_period'], s['classification']) != (o['non_planet_at_period'], o['classification']):
                ch.append(f"{s['tic']}: {o['classification']} -> {s['classification']} ({sigdesc(s)})")
        print(f"- binaries ({len(ch)}): " + ('; '.join(ch) or 'none'))
        ch = []
        for lab, pa, pb in zip('ABC', base['pl'], r['pl']):
            for a, b in zip(pa['stars'], pb['stars']):
                assert a['tic'] == b['tic']
                fa = a['signal']['likely_eclipsing_binary'] if a['signal'] else None
                fb = b['signal']['likely_eclipsing_binary'] if b['signal'] else None
                if a['classification'] != b['classification'] or fa != fb:
                    ch.append(f"{lab} {b['tic']} {a['classification']}{' F' if fa else ''} -> "
                              f"{b['classification']}{' F' if fb else ''} ({sigdesc(b)})")
        print(f"- planets ({len(ch)}): " + ('; '.join(ch) or 'none'))
        ch = []
        for sec in (14, 27):
            for tic, (sig, lab) in r[f'f{sec}']['sigs'].items():
                o = base[f'f{sec}']['sigs'][tic][0]
                if flagged(sig) != flagged(o):
                    ch.append(f"s{sec} {tic} ({lab}) {'flagged' if flagged(o) else 'unflagged'} -> "
                              f"{'flagged' if flagged(sig) else 'unflagged'} ({sigdesc(sig)})")
        print(f"- field ({len(ch)}): " + ('; '.join(ch) or 'none'))
        ch = []
        for ia, ib in zip(base['inj'], r['inj']):
            fa = {(t['tic'], t['index']) for t in ia['flagged']}
            for t in ib['flagged']:
                if (t['tic'], t['index']) not in fa:
                    ch.append(f"{ib['name']} TIC {t['tic']} trial {t['index']} ({t['depth_ppm']:.0f} ppm, "
                              f"P {t['period_days']:.0f} d; {sigdesc(t['run']['signal'])})")
        print(f"- injections newly flagged ({len(ch)}): " + ('; '.join(ch) or 'none'))
        print()

    print('## Rule\n')
    kept = [c for c in COMBOS if not rows[c]['fails']]
    for c in COMBOS:
        r = rows[c]
        print(f"- {HEAD[c]}: {'kept' if not r['fails'] else 'dropped (' + '; '.join(r['fails']) + ')'}; "
              f"binaries identified {r['identified']}")
    best_n = max(rows[c]['identified'] for c in kept)
    tied = [c for c in kept if rows[c]['identified'] == best_n]
    fewest = min(RULES_ON[c] for c in tied)
    chosen = [c for c in tied if RULES_ON[c] == fewest]
    if len(chosen) > 1:
        print(f"\nUnresolved tie between {', '.join(HEAD[c] for c in chosen)}: the rule does not break it.")
    else:
        c = chosen[0]
        note = '' if len(tied) == 1 else f" (tie on {best_n} among {', '.join(HEAD[t] for t in tied)}, fewer rules on)"
        print(f"\nChosen: {HEAD[c]}: secondary_anywhere = {c.startswith('any')}, "
              f"phase_locked = {c.endswith('locked')}{note}. Binaries identified {best_n} of 50"
              + ('.' if best_n >= BLIND_MIN else f' -- FEWER THAN {BLIND_MIN}: the version does not go to the blind test.'))

    res = offline(rows)
    if res is None:
        return
    F, rust = res
    print('\n## Against the offline emulation (b04_features.py, both rules on)\n')
    groups = {}
    for k, v in F.items():
        if 'error' in v or v['set'] == 'field-s1':
            continue
        g = rust.get(k)
        if g is None:
            groups.setdefault('missing', []).append(k)
            continue
        py_any = v['sec_any_loo'] > 5
        rs_any = (g['secondary_anywhere_snr'] or 0) > 5
        py_lock = (v['n_cycles_orbit'] >= 2 and v['mod_corr'] >= 0.8 and v['mod_amp'] == v['mod_amp']
                   and v['mod_amp'] >= 0.5 * g['depth'])
        rs_lock = 'PhaseLocked' in g['flags']
        s = v['set']
        key = 'binaries' if s == 'binaries' else 'planets' if s.startswith('planets') else (
            'field' if s.startswith('field') else 'injections')
        G = groups.setdefault(key, dict(n=0, any_agree=0, lock_agree=0, dev_any=0.0, dev_corr=0.0,
                                        dev_amp=0.0, disagree=[]))
        G['n'] += 1
        G['any_agree'] += py_any == rs_any
        G['lock_agree'] += py_lock == rs_lock
        if g['secondary_anywhere_snr'] is not None:
            G['dev_any'] = max(G['dev_any'], abs(g['secondary_anywhere_snr'] - v['sec_any_loo']))
        if g['phase_locked_corr'] is not None and v['mod_corr'] == v['mod_corr']:
            G['dev_corr'] = max(G['dev_corr'], abs(g['phase_locked_corr'] - v['mod_corr']))
            G['dev_amp'] = max(G['dev_amp'], abs(g['phase_locked_amplitude'] - v['mod_amp']) / g['depth'])
        if py_any != rs_any or py_lock != rs_lock:
            G['disagree'].append(
                f"{k}: python sec_any {v['sec_any_loo']:.2f} at {v['sec_any_loo_phase']:.3f}, corr "
                f"{v['mod_corr']:.2f}, amp/depth {v['mod_amp'] / g['depth']:.2f}, cycles {v['n_cycles_orbit']:.2f}; "
                f"rust {sigdesc(g)}")
    print('| set | signals | SecondaryAnywhere verdict agrees | PhaseLocked verdict agrees | '
          'largest abs. difference of sec_any / corr / amp over depth |')
    print('|---|---|---|---|---|')
    for k in ('binaries', 'planets', 'field', 'injections'):
        G = groups.get(k)
        if G:
            print(f"| {k} | {G['n']} | {G['any_agree']} | {G['lock_agree']} | "
                  f"{G['dev_any']:.3g} / {G['dev_corr']:.3g} / {G['dev_amp']:.3g} |")
    for k in ('binaries', 'planets', 'field', 'injections'):
        G = groups.get(k)
        if G and G['disagree']:
            print(f"\nDisagreements, {k}:\n")
            for x in G['disagree']:
                print(f'- {x}')
    if groups.get('missing'):
        print(f"\nOffline signals without a Rust counterpart: {len(groups['missing'])} "
              f"({', '.join(groups['missing'][:10])})")


main()

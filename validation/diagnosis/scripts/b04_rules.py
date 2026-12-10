"""Offline evaluation of candidate binary rules on engine-0.4 outputs.

Input: /tmp/bin04/features.json (b04_features.py). A rule adds a binary flag to a
reported periodic signal; it never removes one and never changes which signal is
reported. Counts:
  binaries   identified as non-planets at P or P/2 = 36 (0.4) + matched_not_flagged
             signals the rule flags
  planets    recovered planets A/B/C flagged (0.4: 4/88, 4/91, 3/87 = 11/266)
  injections recovered periodic injections flagged (0.4: 2/867)
  field      s1/s14/s27 signals newly flagged, by eye label
Run: ./py b04_rules.py  (writes /tmp/bin04/rules.md)
"""
import json
import numpy as np

F = json.load(open('/tmp/bin04/features.json'))
BINFLAGS = {'OddEvenMismatch', 'SecondaryEclipse', 'VShaped', 'TooDeep'}


def flagged(v):
    return bool(set(v['signal']['flags']) & BINFLAGS)


def g(v, k):
    s = v['signal']
    if k in s:
        return s[k]
    return v.get(k, float('nan'))


RULES = {}


def rule(name):
    def deco(fn):
        RULES[name] = fn
        return fn
    return deco


for T in (5, 8, 10):
    RULES[f'R1a SecondaryAnywhere, plain, > {T}'] = (lambda T: lambda v: v['sec_any_2.0'] > T)(T)
for T in (4, 5, 6, 7):
    RULES[f'R1 SecondaryAnywhere, leave-one-epoch-out, > {T}'] = (lambda T: lambda v: v['sec_any_loo'] > T)(T)
for T in (4.5, 4.0, 3.5, 3.0):
    RULES[f'R2 secondary_snr > {T} (now 5)'] = (lambda T: lambda v: g(v, 'secondary_snr') > T)(T)
for T in (10, 15, 20):
    RULES[f'R3 noise_factor >= {T}'] = (lambda T: lambda v: g(v, 'noise_factor') >= T)(T)
for c, a in ((0.9, 0.5), (0.8, 0.5), (0.8, 0.3), (0.7, 0.5)):
    RULES[f'R4 PhaseLocked cycles>=2, corr>={c}, amp>={a}*depth'] = (
        lambda c, a: lambda v: v['n_cycles_orbit'] >= 2 and v['mod_corr'] >= c
        and np.isfinite(v['mod_amp']) and v['mod_amp'] >= a * g(v, 'depth'))(c, a)
for T in (0.8, 0.85, 0.9):
    RULES[f'R5 WideDip r2 >= {T}'] = (lambda T: lambda v: v['r2'] >= T)(T)
for T in (0.06, 0.08):
    RULES[f'R6 duration/period >= {T}'] = (lambda T: lambda v: g(v, 'duration_days') / g(v, 'period_days') >= T)(T)
for T in (0.02, 0.025, 0.03):
    RULES[f'R7 max(depth, max_event_depth) > {T} (now 0.05)'] = (
        lambda T: lambda v: max(g(v, 'depth'), g(v, 'max_event_depth')) > T)(T)

R1 = 'R1 SecondaryAnywhere, leave-one-epoch-out, > 5'
R4 = 'R4 PhaseLocked cycles>=2, corr>=0.8, amp>=0.5*depth'
COMBOS = {
    'C1 = R1 + R4 (recommended)': [R1, R4],
    'C2 = R1 + R4(corr>=0.9)': [R1, 'R4 PhaseLocked cycles>=2, corr>=0.9, amp>=0.5*depth'],
    'C3 = C1 + R2(>4.5)': [R1, R4, 'R2 secondary_snr > 4.5 (now 5)'],
    'C4 = C1 + R3(>=20)': [R1, R4, 'R3 noise_factor >= 20'],
    'C5 = C1 + R5(r2>=0.9)': [R1, R4, 'R5 WideDip r2 >= 0.9'],
    'C6 = C1 + R7(>0.025)': [R1, R4, 'R7 max(depth, max_event_depth) > 0.025 (now 0.05)'],
}


def evaluate(fire):
    res = dict(bin_new=[], pl={'A': [], 'B': [], 'C': []}, inj=[], field=[])
    for k, v in F.items():
        if flagged(v) or not fire(v):
            continue
        s = v['set']
        if s == 'binaries':
            if v['cls'] == 'matched_not_flagged':
                res['bin_new'].append(v['tic'])
        elif s.startswith('planets'):
            res['pl'][s[-1]].append(v['tic'])
        elif s.startswith('inject'):
            res['inj'].append(f"{v['tic']}:{v['depth_ppm']:.0f}ppm:P{v['P_inj']:.0f}")
        else:
            res['field'].append(f"{s[6:]}:{v['tic']}:{v['label']}")
    return res


BASE_PL = {'A': (4, 88), 'B': (4, 91), 'C': (3, 87)}


def row(name, r):
    pl = ' / '.join(f"{BASE_PL[x][0] + len(r['pl'][x])}/{BASE_PL[x][1]}" for x in 'ABC')
    tot = 11 + sum(len(r['pl'][x]) for x in 'ABC')
    worst = max((BASE_PL[x][0] + len(r['pl'][x])) / BASE_PL[x][1] for x in 'ABC')
    inj = 2 + len(r['inj'])
    return (f"| {name} | {len(r['bin_new'])} ({', '.join(map(str, sorted(r['bin_new'])))}) | {36 + len(r['bin_new'])} | "
            f"{pl} ({tot}/266, worst list {100 * worst:.1f} %) | {inj}/867 ({100 * inj / 867:.1f} %) | "
            f"{len(r['field'])} |")


def main():
    out = ['| rule | binaries newly identified (of 9 matched_not_flagged) | identified (of 50) | planets flagged A / B / C | injections flagged | field signals newly flagged |',
           '|---|---|---|---|---|---|']
    details = []
    for name, fire in RULES.items():
        r = evaluate(fire)
        out.append(row(name, r))
        inj = r['inj'] if len(r['inj']) <= 12 else f"{len(r['inj'])} trials, e.g. {r['inj'][:3]}"
        details.append(f"- {name}: planets {r['pl']}; injections {inj}; field {r['field']}")
    out.append('')
    out.append('| combination | binaries newly identified | identified (of 50) | planets flagged A / B / C | injections flagged | field signals newly flagged |')
    out.append('|---|---|---|---|---|---|')
    for name, parts in COMBOS.items():
        fire = (lambda parts: lambda v: any(RULES[p](v) for p in parts))(parts)
        r = evaluate(fire)
        out.append(row(name, r))
        inj = r['inj'] if len(r['inj']) <= 12 else f"{len(r['inj'])} trials, e.g. {r['inj'][:3]}"
        details.append(f"- {name}: planets {r['pl']}; injections {inj}; field {r['field']}")
    txt = '\n'.join(out) + '\n\nDetails (newly flagged, previously unflagged signals):\n\n' + '\n'.join(details) + '\n'
    open('/tmp/bin04/rules.md', 'w').write(txt)
    print(txt)


if __name__ == '__main__':
    main()

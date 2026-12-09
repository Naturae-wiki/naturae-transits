# Question E: confusion counts of candidate odd/even rules.
from lib import *
import oe
R = json.load(open('e_rules.json'))
pops = {
    'planets (93, should not flag)': [r for r in R if r['kind'] == 'planet'],
    'injected identical (343, should not)': [r for r in R if r['kind'] == 'inj'],
    'quiet signals (21, unlabelled)': [r for r in R if r['kind'] == 'quiet'],
}
for rr in (0.5, 0.8, 0.9):
    pops[f'synthetic EB ratio {rr} found at P/2 (should flag)'] = [r for r in R if r['kind'] == 'eb' and r['ratio'] == rr and r['found'] == 'half']
eb = [r for r in R if r['kind'] == 'eb']
print('synthetic EBs: found at half period', sum(r['found'] == 'half' for r in eb), ', at full', sum(r['found'] == 'full' for r in eb), ', other', sum(r['found'] == 'other' for r in eb), 'of', len(eb))
for cfg in sorted({(r['P_half'], r['depth'], r['ratio']) for r in eb}):
    v = [r for r in eb if (r['P_half'], r['depth'], r['ratio']) == cfg]
    print('   cfg P_half=%.0f depth=%.0f ratio=%.1f: half %d full %d other %d' % (*cfg, sum(r['found'] == 'half' for r in v), sum(r['found'] == 'full' for r in v), sum(r['found'] == 'other' for r in v)))
print()
print(f"{'rule':42s} " + ' | '.join(f'{k[:30]:>30s}' for k in pops))
for name, fn in oe.RULES.items():
    print(f'{name:42s} ' + ' | '.join(f"{sum(fn(r) for r in v):>4d}/{len(v):<4d} flagged".rjust(30) for v in pops.values()))
# EB detail by depth for the best rules
print()
for name in ['R0 engine: sig_white > 3', 'R1 sig_white / F > 3', 'R2 scatter-based t > t_crit(dof)', 'R3 scatter-based t > 3', 'R4a sig_white > 3 and rel > 0.10', 'R6 leave-one-out min sig > 3', 'R8 leave-one-out and / F > 3', 'R9 / F > 3 and rel > 0.10']:
    fn = oe.RULES[name]
    s = []
    for cfg in sorted({(r['P_half'], r['depth'], r['ratio']) for r in eb}):
        v = [r for r in eb if (r['P_half'], r['depth'], r['ratio']) == cfg and r['found'] == 'half']
        s.append(f"{cfg[0]:.0f}/{cfg[1]/1000:.0f}k/{cfg[2]}:{sum(fn(r) for r in v)}/{len(v)}")
    print(f'{name:42s} ' + ' '.join(s))
pl = pops['planets (93, should not flag)']
print('\nplanets: rel distribution of flagged by engine:', np.round(sorted(r['rel'] for r in pl if r.get('sig_white', 0) > 3), 3))
print('quiet signals flagged by each rule (tic, P):')
for name in ['R0 engine: sig_white > 3', 'R1 sig_white / F > 3', 'R6 leave-one-out min sig > 3', 'R8 leave-one-out and / F > 3']:
    print('  ', name, [(r['tic'], round(r['P'], 2), round(r['rel'], 2)) for r in pops['quiet signals (21, unlabelled)'] if oe.RULES[name](r)])

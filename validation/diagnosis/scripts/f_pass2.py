# Question F: what the unchanged engine reports after the first periodic signal is masked.
from lib import *
import glob, sys
d = sys.argv[1] if len(sys.argv) > 1 else 'pass2_1.5'
N = json.load(open('noise.json'))
KEYS = ['1', '1.3333333333333333', '2', '3', '4', '6', '8']
def Fk(tic, sec, dur): return N[f'{tic}_{sec}']['F_slide'][min(KEYS, key=lambda k: abs(float(k) - dur * 24))]
def load(tic):
    f = f'{d}/{tic}.json'
    return json.load(open(f)) if os.path.exists(f) else None
print('== the two known planets that lost the slot')
for s in planets():
    if s['tic'] in (9989136, 17385917):
        r = load(s['tic']); p = r['periodic'][0] if r['periodic'] else None
        print(s['tic'], 'P_cat', s['period_days'], 'pass1', round(s['signal']['period_days'], 4), '-> pass2', p and (round(p['period_days'], 4), round(p['snr'], 1), round(p['duration_days'] * 24, 1), p['n_transits'], p['flags']))
print('== quiet stars with a first signal (21)')
q2 = []
for c in quiet():
    if not c['periodic']: continue
    r = load(c['tic']); p = r['periodic'][0] if r['periodic'] else None
    q2.append((c['tic'], p, p and p['snr'] / Fk(c['tic'], 1, p['duration_days'])))
    print(c['tic'], 'pass1 P=%.3f' % c['periodic']['period_days'], '-> pass2', p and ('P=%.3f snr=%.1f noise-aware=%.1f' % (p['period_days'], p['snr'], p['snr'] / Fk(c['tic'], 1, p['duration_days']))), 'dips', len(r['dips']))
print('quiet: second signal >= 7.1:', sum(1 for _, p, _ in q2 if p), 'of', len(q2), '; noise-aware >= 7.1:', sum(1 for _, p, s in q2 if p and s >= 7.1))
print('== planets (pass 1 had a signal)')
rec = []; oth = []
for s in planets():
    if not s['signal']: continue
    r = load(s['tic']); p = r['periodic'][0] if r['periodic'] else None
    if p is None: continue
    rel = abs(p['period_days'] - s['period_days']) / s['period_days']
    alias = min(abs(p['period_days'] / s['period_days'] - k) for k in [0.5, 1, 2, 1/3, 3, 2/3, 1.5])
    na = p['snr'] / Fk(s['tic'], s['sector'], p['duration_days'])
    (rec if rel <= 0.01 else oth).append((s['tic'], s['classification'], round(p['period_days'], 3), round(p['snr'], 1), round(na, 1), p['flags'], round(alias, 3)))
print('planets with a second signal >= 7.1:', len(rec) + len(oth), 'of', sum(1 for s in planets() if s['signal']))
print('  at the catalogue period (planet found in pass 2):', rec)
print('  other periods:', len(oth), '; of them noise-aware >= 7.1:', sum(1 for x in oth if x[4] >= 7.1))
for x in oth: print('    ', x)

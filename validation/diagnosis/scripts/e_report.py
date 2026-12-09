# Summaries of e_planets.json.
from lib import *
R = json.load(open('e_planets.json'))
fl = [r for r in R if r['flagged']]; nf = [r for r in R if not r['flagged']]
print('check: my white sigma vs engine (max abs diff):', max(abs(r['base']['sig_white'] - r['sig_engine']) for r in R if r['base'] and 'sig_white' in r['base']))
print(f"{'tic':>9} {'snr':>6} {'P':>6} {'n':>3} {'dur':>4} {'T14':>4} {'drift':>5} {'ttv':>5} | {'sigE':>5} {'rel':>5} | al  loc  al+loc wide | t_sc  tcrit chi2 | F  sig/F")
for r in sorted(fl, key=lambda r: r['snr']):
    b = r['base']; g = lambda k: r[k]['sig_white'] if r[k] and 'sig_white' in r[k] else np.nan
    print(f"{r['tic']:>9} {r['snr']:6.0f} {r['P']:6.3f} {r['n_tr']:>3} {r['dur_h']:4.1f} {r['T14_h']:4.1f} {r['drift_min']:5.1f} {r['ttv_rms']:5.1f} | {r['sig_engine']:5.1f} {r['rel_engine']:5.3f} | "
          f"{g('aligned'):4.1f} {g('local'):4.1f} {g('aligned_local'):4.1f} {g('wide'):4.1f} | {b.get('t_scatter', np.nan):5.1f} {b.get('tcrit', np.nan):5.1f} {b['chi2_all']:5.1f} | {r['F']:.2f} {r['sig_engine']/r['F']:.1f}")
def cnt(fn):
    return sum(1 for r in R if fn(r))
print('\nratio box dur / T14: flagged median %.2f, unflagged median %.2f' % (np.median([r['dur_h'] / r['T14_h'] for r in fl]), np.median([r['dur_h'] / r['T14_h'] for r in nf])))
print('box shorter than 0.8 T14: flagged %d/%d, unflagged %d/%d' % (sum(r['dur_h'] < 0.8 * r['T14_h'] for r in fl), len(fl), sum(r['dur_h'] < 0.8 * r['T14_h'] for r in nf), len(nf)))
print('T14 > 6 h (longer than the longest box): flagged %d, unflagged %d' % (sum(r['T14_h'] > 6 for r in fl), sum(r['T14_h'] > 6 for r in nf)))
print('chi2 of event depths about common mean (white errors): flagged median %.1f, unflagged median %.1f, unflagged snr>46 median %.1f' %
      (np.median([r['base']['chi2_all'] for r in fl]), np.median([r['base']['chi2_all'] for r in nf]), np.median([r['base']['chi2_all'] for r in nf if r['snr'] > 46])))
print('n events: flagged', sorted(r['base']['n_events'] for r in fl))
print('\nvariant: flagged-by-engine (18) still > 3 | unflagged (75) newly > 3')
for k in ['base', 'aligned', 'local', 'aligned_local', 'wide']:
    a = sum(1 for r in fl if r[k] and r[k].get('sig_white', 0) > 3); b = sum(1 for r in nf if r[k] and r[k].get('sig_white', 0) > 3)
    print(f'  {k:14s} {a:3d} | {b:3d}')

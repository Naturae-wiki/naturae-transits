# Which planets / quiet signals change between white and noise-aware reporting in a variant.
import sys
from lib import *
from variants_report import signal
V = json.load(open(f'var_{sys.argv[1]}.json'))
st = {(r['tic'], r['sector']): r for r in V if r['kind'] == 'star'}
for s in planets():
    r = st[(s['tic'], s['sector'])]
    w = signal(r, 'white', False); n = signal(r, 'noise-aware', False); n2 = signal(r, 'noise-aware', True)
    ok = lambda g: g is not None and abs(g[0] - s['period_days']) / s['period_days'] <= 0.01
    if ok(w) != ok(n) or ok(n) != ok(n2):
        print('planet', s['tic'], 'P_cat %.4f' % s['period_days'], 'white', w and round(w[0], 4), ok(w), '| noise-aware', round(r['peak_na']['period'], 4), 'snr/F %.1f (white %.1f)' % (r['peak_na']['snr_na'], r['peak_na']['snr']), ok(n), '| +two-event', ok(n2))
for c in quiet():
    r = st[(c['tic'], 1)]
    n = signal(r, 'noise-aware', False); n2 = signal(r, 'noise-aware', True)
    if n: print('quiet', c['tic'], 'noise-aware P=%.3f snr/F=%.1f dur=%.1fh' % (n[0], r['peak_na']['snr_na'], n[2] * 24), 'kept by two-event rule' if n2 else 'rejected by two-event rule')

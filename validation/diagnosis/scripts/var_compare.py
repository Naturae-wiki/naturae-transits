# Planets recovered in one variant/mode but not in another.
import sys
from lib import *
from variants_report import signal
def rec(name, mode, drule):
    V = json.load(open(f'var_{name}.json')); st = {(r['tic'], r['sector']): r for r in V if r['kind'] == 'star'}
    out = {}
    for s in planets():
        g = signal(st[(s['tic'], s['sector'])], mode, drule)
        out[s['tic']] = g is not None and abs(g[0] - s['period_days']) / s['period_days'] <= 0.01
    return out
a = rec('base', 'white', False)
for name in sys.argv[1:]:
    for mode in ['white', 'noise-aware']:
        for dr in [False, True]:
            b = rec(name, mode, dr)
            print(f'{name} {mode} two-event={dr}: lost vs engine {[t for t in a if a[t] and not b[t]]}, gained {[t for t in a if b[t] and not a[t]]}')

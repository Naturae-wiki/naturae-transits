# Threshold sweep for the noise-aware periodic snr (two-event rule on), per variant.
import sys
from lib import *
from variants_report import two_event_ok
TR = inject()['trials']
for name in sys.argv[1:]:
    V = json.load(open(f'var_{name}.json'))
    st = {(r['tic'], r['sector']): r for r in V if r['kind'] == 'star'}; tr = {r['i']: r for r in V if r['kind'] == 'trial'}
    for thr in [5.0, 6.0, 7.1, 8.0]:
        def sig(r):
            p = r['peak_na']
            return (p['period'],) if p['snr_na'] >= thr and two_event_ok(r['events_na']) else None
        q = sum(sig(st[(c['tic'], 1)]) is not None for c in quiet())
        pl = sum(1 for s in planets() if (g := sig(st[(s['tic'], s['sector'])])) and abs(g[0] - s['period_days']) / s['period_days'] <= 0.01)
        inj = sum(1 for i, x in enumerate(TR) if x['kind'] == 'periodic' and x['depth_ppm'] in (500.0, 1000.0)
                  and (g := sig(tr[i])) and abs(g[0] - x['period_days']) / x['period_days'] <= 0.01)
        sp = sum(sig(tr[i]) is not None for i, x in enumerate(TR) if x['kind'] == 'single')
        # noise-aware dips at thresholds
        print(f'{name} noise-aware snr >= {thr}: quiet periodic {q}/41, planets {pl}/100, injected 500/1000 ppm {inj}/160, single->periodic {sp}/60')
        if thr == 6.0:
            eng = {s['tic'] for s in planets() if s['classification'] == 'recovered'}
            got = {s['tic'] for s in planets() if (g := sig(st[(s['tic'], s['sector'])])) and abs(g[0] - s['period_days']) / s['period_days'] <= 0.01}
            print('      at 6.0 gained vs engine', sorted(got - eng), 'lost', sorted(eng - got))

# Question D: rules separating a genuine few-transit signal from one event paired with noise or a gap.
from lib import *
import engine_py
N = json.load(open('noise.json'))
KEYS = ['1', '1.3333333333333333', '2', '3', '4', '6', '8']
def Fk(tic, sec, dur): return N[f'{tic}_{sec}']['F_slide'][min(KEYS, key=lambda k: abs(float(k) - dur * 24))]
I = inject(); TR = I['trials']
BI = json.load(open('batch_inject.json'))
assert all(b['i'] == k for k, b in enumerate(BI))

def edge_d(t, x):
    return min(abs(x - y) for s in segments(t) for y in s)

def describe(events, F, t=None):
    ev = [x for x in events if x['n'] > 0]
    for x in ev:
        x['snrF'] = x['snr'] / F
        if t is not None: x['edge'] = edge_d(t, x['centre'])
    return ev

def ratio2(ev):
    srt = sorted(ev, key=lambda x: -x['snr'])
    return (srt[1]['depth'] / srt[0]['depth']) if len(srt) >= 2 and srt[0]['depth'] > 0 else -np.inf

def rules(ev):
    good = lambda s, c=0.5, key='snr': [x for x in ev if x['cover'] >= c and x[key] >= s]
    srt = sorted(ev, key=lambda x: -x['snr'])
    ratio = (srt[1]['depth'] / srt[0]['depth']) if len(srt) >= 2 and srt[0]['depth'] > 0 else -np.inf
    return {
        'n_ev>=2 (any data)': len(ev) >= 2,
        '2 events cover>=0.5 & snr>=3': len(good(3)) >= 2,
        '2 events cover>=0.5 & snr>=5': len(good(5)) >= 2,
        '2 events cover>=0.5 & snr/F>=3': len(good(3, key='snrF')) >= 2,
        '2nd/1st depth >= 0.5': ratio >= 0.5,
        'snr>=5 & ratio>=0.5': len(good(5)) >= 2 and ratio >= 0.5,
        'cover>=0.5 & snr>=3 & ratio>=0.5': len(good(3)) >= 2 and ratio2(good(3, 0.5, 'snr')) >= 0.5,
        'cover>=0.5 & ratio>=0.5': len(good(-np.inf)) >= 2 and ratio2(good(-np.inf)) >= 0.5,
        'snr/F>=3 & ratio>=0.5': len(good(3, key='snrF')) >= 2 and ratio >= 0.5,
    }

pops = {}
# quiet-star signals (all 21; the 7 with P 12.9-13.9 d separately)
for c in quiet():
    g = c['periodic']
    if not g: continue
    t, f, e = load_clean(c['tic'], 1)
    ev = describe(engine_py.events(t, f, e, g['period_days'], g['t0_btjd'], g['duration_days']), Fk(c['tic'], 1, g['duration_days']), t)
    key = 'quiet 13-d (7)' if 12.9 < g['period_days'] < 14 else 'quiet other (14)'
    pops.setdefault(key, []).append(rules(ev))
# injected single dips that became periodic signals
for k, x in enumerate(TR):
    g = x['run']['signal']
    if x['kind'] == 'single' and g:
        b = BI[k]; assert abs(b['peak']['snr'] - g['snr']) < 1e-6, (k, b['peak']['snr'], g['snr'])
        pops.setdefault('injected single -> periodic (58)', []).append(rules(describe(b['events'], Fk(x['tic'], 1, g['duration_days']))))
    if x['kind'] == 'periodic' and x['recovered'] and x['period_days'] >= 7:
        b = BI[k]; assert abs(b['peak']['snr'] - g['snr']) < 1e-6
        nev = sum(1 for y in b['events'] if y['n'] > 0)
        pops.setdefault(f"inj P={x['period_days']:.0f} d {x['depth_ppm']:.0f} ppm", []).append(rules(describe(b['events'], Fk(x['tic'], 1, g['duration_days']))))
# known planets with <= 3 transits in the engine signal, recovered
for s in planets():
    g = s['signal']
    if not g or s['classification'] != 'recovered' or g['n_transits'] > 3: continue
    t, f, e = load_clean(s['tic'], s['sector'])
    ev = describe(engine_py.events(t, f, e, g['period_days'], g['t0_btjd'], g['duration_days']), Fk(s['tic'], s['sector'], g['duration_days']), t)
    pops.setdefault(f"known planets, recovered, {g['n_transits']} transits", []).append(rules(ev))
names = list(next(iter(pops.values()))[0].keys())
for n in names:
    print(f'{n}:  ' + ';  '.join(f"{p} {sum(r[n] for r in rs)}/{len(rs)}" for p, rs in pops.items()))

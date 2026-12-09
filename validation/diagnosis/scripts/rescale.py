# Question A: divide each recorded snr by the star's measured noise factor F(D)
# (robust std of the engine's own box statistic at that duration) and count survivors.
# F is measured on the curve with the reported signal masked ('masked') and, to show what
# an engine could compute without knowing the signal, on the whole curve ('unmasked').
from lib import *
N = json.load(open('noise.json'))
KEYS = ['1', '1.3333333333333333', '2', '3', '4', '6', '8']
def key(dur_days):
    h = dur_days * 24
    return min(KEYS, key=lambda k: abs(float(k) - h))

_unm = {}
def F_unmasked(tic, sec, k):
    if (tic, sec, k) not in _unm:
        t, f, e = load_clean(tic, sec)
        _unm[(tic, sec, k)] = robust_std(box_series(t, f, e, float(k) / 24)[2])
    return _unm[(tic, sec, k)]

def F(tic, sec, dur, mode):
    k = key(dur)
    return N[f'{tic}_{sec}']['F_slide'][k] if mode == 'masked' else F_unmasked(tic, sec, k)

res = {}
for mode in ['masked', 'unmasked']:
    print(f'\n######## F {mode}')
    q = quiet()
    per = [(c['tic'], c['periodic']) for c in q if c['periodic']]
    keep = [(tic, p['snr'] / F(tic, 1, p['duration_days'], mode)) for tic, p in per]
    print('quiet periodic: kept %d of %d at 7.1' % (sum(s >= 7.1 for _, s in keep), len(keep)),
          sorted([(tic, round(s, 1)) for tic, s in keep if s >= 7.1], key=lambda x: -x[1]))
    dips = [(c['tic'], d) for c in q for d in c['dips']]
    kd = [(tic, d, d['snr'] / F(tic, 1, d['duration_days'], mode)) for tic, d in dips]
    print('quiet dips: kept %d of %d at 8 (not matching periodic: %d of %d)' % (
        sum(s >= 8 for _, _, s in kd), len(kd),
        sum(s >= 8 for _, d, s in kd if not d['matches_periodic']), sum(not d['matches_periodic'] for _, d in dips)))
    print('   dips kept by star:', {tic: sum(1 for t2, _, s in kd if t2 == tic and s >= 8) for tic in sorted({t for t, _ in dips})})
    # planets
    P = [s for s in planets() if s['classification'] == 'recovered']
    kp = [(s['tic'], s['signal']['snr'], s['signal']['snr'] / F(s['tic'], s['sector'], s['signal']['duration_days'], mode)) for s in P]
    lost = [(t, round(a, 1), round(b, 1)) for t, a, b in kp if b < 7.1]
    print('known planets recovered: kept %d of %d at 7.1; lost:' % (len(P) - len(lost), len(P)), lost)
    # injections
    I = inject()
    for dep in [200, 500, 1000, 2000]:
        for per_d in [1, 3, 7, 12]:
            tr = [x for x in I['trials'] if x['kind'] == 'periodic' and x['depth_ppm'] == dep and x['period_days'] == per_d]
            rec = [x for x in tr if x['recovered']]
            k = [x for x in rec if x['run']['signal']['snr'] / F(x['tic'], 1, x['run']['signal']['duration_days'], mode) >= 7.1]
            print(f'  inject {dep} ppm P={per_d}: recovered {len(rec)}/{len(tr)} -> noise-aware {len(k)}/{len(tr)}')
    sing = [x for x in I['trials'] if x['kind'] == 'single']
    for dep in [1000, 2000, 5000]:
        tr = [x for x in sing if x['depth_ppm'] == dep]
        def rec_after(x):
            for d in x['run']['dips']:
                if abs(d['t0_btjd'] - x['t_inj']) <= 0.05 and not d['near_gap'] and d['snr'] / F(x['tic'], 1, d['duration_days'], mode) >= 8:
                    return True
            return False
        sp = [x for x in tr if x['run']['signal']]
        spk = [x for x in sp if x['run']['signal']['snr'] / F(x['tic'], 1, x['run']['signal']['duration_days'], mode) >= 7.1]
        print(f'  single {dep} ppm: dip recovered {sum(x["recovered"] for x in tr)}/{len(tr)} -> noise-aware {sum(rec_after(x) for x in tr)}/{len(tr)};'
              f' spurious periodic {len(sp)} -> {len(spk)}')

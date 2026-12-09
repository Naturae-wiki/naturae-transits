"""Fidelity of the Rust engine (0.2.0) against the Python replica (var_base.json).

  ./py fidelity.py [--jobs N] [--reuse]      (run from /tmp/naturae-diagnosis)

Runs the Rust CLI once per star-sector (RAYON_NUM_THREADS=1, so wall times are single-thread),
compares with the Python record, prints the disagreements and the three totals."""
import sys, os, json, subprocess, time, statistics
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from concurrent.futures import ThreadPoolExecutor
from lib import quiet, planets, FILES, BIN, HERE
from variants_report import signal

OUT = HERE + '/rust_reports'
HK = {3: 1, 4: 4 / 3, 6: 2, 9: 3, 12: 4, 18: 6}
JOBS = int(sys.argv[sys.argv.index('--jobs') + 1]) if '--jobs' in sys.argv else 1
REUSE = '--reuse' in sys.argv
os.makedirs(OUT, exist_ok=True)

V = json.load(open(HERE + '/var_base.json'))
PY = {(r['tic'], r['sector']): r for r in V if r['kind'] == 'star'}
Q = [(c['tic'], 1) for c in quiet()]
PL = planets()
ALL = list(dict.fromkeys(Q + [(s['tic'], s['sector']) for s in PL]))


def run(key):
    tic, sec = key
    path = f'{OUT}/{tic}_{sec}.json'
    if REUSE and os.path.exists(path):
        d = json.load(open(path))
        return key, d['report'], d['wall']
    env = dict(os.environ, RAYON_NUM_THREADS='1')
    t = time.time()
    p = subprocess.run([BIN, 'analyze', FILES[f'{tic}_{sec}']], capture_output=True, text=True, env=env)
    wall = time.time() - t
    s = p.stdout
    rep = json.loads(s[s.index('{'):])
    json.dump(dict(report=rep, wall=wall), open(path, 'w'))
    return key, rep, wall


with ThreadPoolExecutor(JOBS) as ex:
    res = list(ex.map(run, ALL))
RS = {k: r for k, r, _ in res}
WALL = {k: w for k, _, w in res}


def rust_signal(rep):
    return rep['periodic'][0] if rep['periodic'] else None


def py_info(r):
    sg = signal(r, 'noise-aware', True)
    p = r['peak_na']
    return sg, p, p['snr'] / p['snr_na']


rows = []
for k in ALL:
    py, rs = PY[k], RS[k]
    sg, pk, Fpy = py_info(py)
    ru = rust_signal(rs)
    why = []
    d = dict(key=k, py_sig=sg is not None, ru_sig=ru is not None, py_snr_na=pk['snr_na'], py_F=Fpy, ru=ru, pk=pk)
    if (sg is not None) != (ru is not None):
        why.append('signal present/absent')
    elif sg is not None:
        dp = abs(ru['period_days'] - sg[0]) / sg[0]
        ds = abs(ru['snr'] - pk['snr_na']) / pk['snr_na']
        d.update(dper=dp, dsnr=ds, dt0=abs(ru['t0_btjd'] - sg[1]), ddur=abs(ru['duration_days'] - sg[2]),
                 dF=ru['noise_factor'] - Fpy)
        if dp > 1e-6: why.append('period')
        if ds > 0.01: why.append('snr')
    pd, rd = py['dips_na'], rs['dips']
    unm_py = [x for x in pd if not any(abs(x['t0'] - y['t0_btjd']) < 0.01 and abs(x['duration'] - y['duration_days']) < 1e-6 for y in rd)]
    unm_ru = [y for y in rd if not any(abs(x['t0'] - y['t0_btjd']) < 0.01 and abs(x['duration'] - y['duration_days']) < 1e-6 for x in pd)]
    d.update(n_py_dips=len(pd), n_ru_dips=len(rd), unm_py=unm_py, unm_ru=unm_ru)
    if unm_py or unm_ru or len(pd) != len(rd):
        why.append('dips')
    d['why'] = why
    rows.append(d)

# F of the dips in Python: per duration hours
def dip_F(py, dur):
    return py['F'][str(dur * 24)] if str(dur * 24) in py['F'] else py['F'][str(round(dur * 24))]

print('=== disagreements (star, python vs rust)')
for d in rows:
    if not d['why']:
        continue
    k = d['key']
    print(f"TIC {k[0]} s{k[1]}: {', '.join(d['why'])}")
    print(f"   python: signal={d['py_sig']} snr_na={d['py_snr_na']:.4f} F={d['py_F']:.4f} (peak snr white {d['pk']['snr']:.3f}, P={d['pk']['period']:.6f} dur={d['pk']['duration']:.5f})")
    ru = d['ru']
    if ru:
        print(f"   rust:   signal=True snr={ru['snr']:.4f} F={ru['noise_factor']:.4f} white={ru['snr_white']:.3f} P={ru['period_days']:.6f} dur={ru['duration_days']:.5f} flags={ru['flags']}")
    else:
        print('   rust:   signal=False')
    print(f"   dips python {d['n_py_dips']} rust {d['n_ru_dips']}")
    for x in d['unm_py']:
        Fh = dip_F(PY[k], x['duration'])
        print(f"     python-only dip t0={x['t0']:.4f} dur={x['duration']*24:.2f}h snr_na={x['snr']:.4f} F_py={Fh:.4f}")
    for y in d['unm_ru']:
        print(f"     rust-only   dip t0={y['t0_btjd']:.4f} dur={y['duration_days']*24:.2f}h snr={y['snr']:.4f} F={y['noise_factor']:.4f}")

# totals
qk = set(Q)
q_per = sum(1 for k in Q if RS[k]['periodic'])
q_dips = sum(len(RS[k]['dips']) for k in Q)
rec = []
for s in PL:
    ru = rust_signal(RS[(s['tic'], s['sector'])])
    rec.append(ru is not None and abs(ru['period_days'] - s['period_days']) / s['period_days'] <= 0.01)
print(f'\n=== totals (Rust | expected): quiet periodic {q_per}/41 | 2;  quiet dips {q_dips} | 12;  planets recovered {sum(rec)}/100 | 91')
pq = sum(1 for k in Q if py_info(PY[k])[0]); pd_ = sum(len(PY[k]['dips_na']) for k in Q)
print(f'    python recomputed: quiet periodic {pq}, quiet dips {pd_}')
print(f'    stars compared {len(ALL)}; clean agreement {sum(1 for d in rows if not d["why"])}')
print('    max over agreeing signals: dper %.2e, dsnr %.2e, dt0 %.2e, ddur %.2e' % tuple(
    max([d[x] for d in rows if x in d] or [0]) for x in ('dper', 'dsnr', 'dt0', 'ddur')))

# flags
FL = {'OddEvenMismatch', 'SecondaryEclipse', 'VShaped', 'TooDeep'}
oe = sum(1 for s, r in zip(PL, rec) if r and 'OddEvenMismatch' in rust_signal(RS[(s['tic'], s['sector'])])['flags'])
anyf = sum(1 for s, r in zip(PL, rec) if r and FL & set(rust_signal(RS[(s['tic'], s['sector'])])['flags']))
print(f'=== flags on recovered planets: OddEvenMismatch {oe}, any of {sorted(FL)} {anyf}')
w = sorted(WALL.values())
print(f'=== wall time per star (RAYON_NUM_THREADS=1, jobs={JOBS}): median {statistics.median(w):.2f} s, min {w[0]:.2f}, max {w[-1]:.2f}')

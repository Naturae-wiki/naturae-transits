# Check the Python replicas (BLS peak and dips) against the engine's recorded results on all 141 stars.
from lib import *
B = json.load(open('batch_stars.json'))
bad = 0; n = 0; dip_ok = 0; dip_n = 0
for c in quiet():
    b = B[f"{c['tic']}_1"]
    if c['periodic']:
        n += 1; bad += abs(b['peak']['snr'] - c['periodic']['snr']) > 1e-6 or abs(b['peak']['period'] - c['periodic']['period_days']) > 1e-9
    eng = sorted((round(d['t0_btjd'], 5), round(d['snr'], 4)) for d in c['dips'])
    py = sorted((round(d['t0'], 5), round(d['snr'], 4)) for d in b['dips'])
    dip_n += 1; dip_ok += eng == py
    if eng != py: print('dip mismatch', c['tic'], eng, py)
for s in planets():
    b = B[f"{s['tic']}_{s['sector']}"]
    if s['signal']:
        n += 1; x = abs(b['peak']['snr'] - s['signal']['snr']) > 1e-6 or abs(b['peak']['period'] - s['signal']['period_days']) > 1e-9
        bad += x
        if x: print('bls mismatch', s['tic'], b['peak']['period'], s['signal']['period_days'], b['peak']['snr'], s['signal']['snr'])
    if s['n_dips'] != len(b['dips']): print('n_dips mismatch', s['tic'], s['n_dips'], len(b['dips']))
print(f'BLS peaks: {n - bad}/{n} identical; dips identical on {dip_ok}/{dip_n} quiet stars')

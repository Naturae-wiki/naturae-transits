# Question F: iterative masking on the two planets that lost the slot, white and noise-aware ranking.
from lib import *
import blspy
N = json.load(open('noise.json'))
HK = {3: '1', 4: '1.3333333333333333', 6: '2', 9: '3', 12: '4', 18: '6'}
for s in planets():
    if s['tic'] not in (9989136, 17385917): continue
    t, f, e = load_clean(s['tic'], s['sector'])
    F = {m: N[f"{s['tic']}_{s['sector']}"]['F_slide'][HK[m]] for m in HK}
    print(f"TIC {s['tic']} P_cat {s['period_days']}  F by box hours:", {round(m / 3, 2): round(v, 2) for m, v in F.items()})
    mask = np.ones(len(t), bool)
    for k in range(4):
        peak, per, _ = blspy.search(t, f, e, mask=mask)
        na = max(per.values(), key=lambda b: b['snr'] / F[b['m']])
        print(f"  pass {k+1}: white best P={peak['period']:.4f} snr={peak['snr']:.1f} dur={peak['duration']*24:.1f}h | "
              f"noise-aware best P={na['period']:.4f} snr/F={na['snr']/F[na['m']]:.1f} (white {na['snr']:.1f}) dur={na['duration']*24:.1f}h")
        hit = [b for b in per.values() if abs(b['period'] - s['period_days']) / s['period_days'] < 0.01]
        if hit: print('     planet is the best box at durations', [round(b['m'] / 3, 2) for b in hit])
        mask &= ~in_transit(t, peak['period'], peak['t0'], peak['duration'], 2.0)

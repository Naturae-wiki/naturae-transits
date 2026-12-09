# Question D: per-event view of the quiet-star periodic signals (engine parameters, python per-event stats).
from lib import *
import engine_py
ev = json.load(open('sector1_events.json')); edges = [x for s in ev['segments'] for x in s]
N = json.load(open('noise.json'))
for c in quiet():
    p = c['periodic']
    if not p: continue
    t, f, e = load_clean(c['tic'], 1)
    E = engine_py.events(t, f, e, p['period_days'], p['t0_btjd'], p['duration_days'])
    print(f"{c['tic']} P={p['period_days']:.3f} dur={p['duration_days']*24:.1f}h snr={p['snr']:.1f} n_tr={p['n_transits']} oe={p['odd_even_sigma']:.1f} {p['flags']}")
    if p['period_days'] > 7:
        for x in E:
            de = min(abs(x['centre'] - y) for y in edges)
            print(f"     epoch {x['epoch']} t={x['centre']:.3f} cover={x['cover']:.2f} depth={x['depth']*1e6 if x['n'] else 0:.0f}ppm snr={x['snr'] if x['n'] else 0:.1f} d_orbit_edge={de:.2f}")

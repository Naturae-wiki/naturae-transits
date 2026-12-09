# Question D: per-event stats of known planets whose engine signal has exactly 2 (or 3) transits.
from lib import *
import engine_py
ev1 = json.load(open('sector1_events.json'))
out = []
for s in planets():
    g = s['signal']
    if not g or g['n_transits'] > 3: continue
    t, f, e = load_clean(s['tic'], s['sector'])
    E = [x for x in engine_py.events(t, f, e, g['period_days'], g['t0_btjd'], g['duration_days']) if x['n'] > 0]
    segs = segments(t)
    edges = [x for sg in segs for x in sg]
    for x in E: x['d_edge'] = float(min(abs(x['centre'] - y) for y in edges))
    out.append(dict(tic=s['tic'], cls=s['classification'], P=g['period_days'], snr=g['snr'], n_tr=g['n_transits'], flags=g['flags'], events=E))
    print(s['tic'], s['classification'], 'P=%.3f snr=%.1f n=%d' % (g['period_days'], g['snr'], g['n_transits']),
          ' '.join(f"[c{x['cover']:.2f} {x['depth']*1e6:.0f}ppm snr{x['snr']:.1f} edge{x['d_edge']:.2f}]" for x in E))
json.dump(out, open('d_planets2.json', 'w'), default=float)

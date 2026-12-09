# Question B: where in time do the 83 dips and the 21 periodic signals' events sit?
from lib import *
ev = json.load(open('sector1_events.json'))
dumps = np.array(ev['dumps'])
segs = ev['segments']                    # two orbits
edges = np.array([x for s in segs for x in s])
JIT = (1347.70, 1349.35)                 # cluster of short gaps (pointing jitter) in orbit 2
q = quiet()
T0, _, _ = load_clean(24265684, 1)

def where(x, t):
    d_edge = float(np.min(np.abs(edges - x)))
    return dict(d_gap=dist_to_gap(t, x), d_orbit_edge=d_edge, d_dump=float(np.min(np.abs(dumps - x))),
                in_jit=JIT[0] <= x <= JIT[1])

rows = []
for c in q:
    t, f, e = load_clean(c['tic'], 1)
    for d in c['dips']:
        w = where(d['t0_btjd'], t); w.update(tic=c['tic'], t=d['t0_btjd'], snr=d['snr'], dur=d['duration_days'] * 24,
                                            match=d['matches_periodic'], near_gap=d['near_gap'])
        rows.append(w)
json.dump(rows, open('dip_times.json', 'w'))
n = len(rows)
def share(cond, sub=None):
    R = [r for r in rows if (sub is None or sub(r))]
    return f'{sum(cond(r) for r in R)}/{len(R)}'
nm = lambda r: not r['match']
print('dips: total', n, ' not matching periodic', sum(nm(r) for r in rows))
for lab, cond in [('within 1 d of orbit start/end', lambda r: r['d_orbit_edge'] <= 1.0),
                  ('within 0.5 d of orbit start/end', lambda r: r['d_orbit_edge'] <= 0.5),
                  ('within 0.25 d of a momentum dump', lambda r: r['d_dump'] <= 0.25),
                  ('in jitter window 1347.70-1349.35', lambda r: r['in_jit']),
                  ('within 0.25 d of any gap edge', lambda r: r['d_gap'] <= 0.25),
                  ('flagged near_gap', lambda r: r['near_gap']),
                  ('any of: orbit edge<=1d, jitter, dump<=0.25', lambda r: r['d_orbit_edge'] <= 1 or r['in_jit'] or r['d_dump'] <= 0.25)]:
    print(f'  {lab:45s} all {share(cond)}   not-matching {share(cond, nm)}')

# expected share under uniform placement over the data (use one curve's timestamps)
def frac(cond):
    return np.mean([cond(where(x, T0)) for x in T0[::20]])
print('share of data (time) in each window:')
for lab, cond in [('orbit edge<=1 d', lambda r: r['d_orbit_edge'] <= 1.0), ('orbit edge<=0.5 d', lambda r: r['d_orbit_edge'] <= 0.5),
                  ('dump<=0.25 d', lambda r: r['d_dump'] <= 0.25), ('jitter', lambda r: r['in_jit']),
                  ('gap<=0.25 d', lambda r: r['d_gap'] <= 0.25),
                  ('union orbit<=1, jitter, dump<=0.25', lambda r: r['d_orbit_edge'] <= 1 or r['in_jit'] or r['d_dump'] <= 0.25)]:
    print(f'  {lab:40s} {frac(cond):.3f}')

# Coincidence across stars: for each dip, how many OTHER stars have a dip within 0.1 d?
ts = np.array([r['t'] for r in rows]); tics = np.array([r['tic'] for r in rows])
co = [len(set(tics[(np.abs(ts - r['t']) <= 0.1) & (tics != r['tic'])])) for r in rows]
print('dips with >=1 other star dipping within 0.1 d:', sum(c >= 1 for c in co), 'of', n, '; >=2 others:', sum(c >= 2 for c in co))
rng = np.random.default_rng(0)
sims = []
for _ in range(2000):
    tr = rng.choice(T0, size=n)
    sims.append(sum(len(set(tics[(np.abs(tr - x) <= 0.1) & (tics != tc)])) >= 1 for x, tc in zip(tr, tics)))
print('  same count under uniform random times (2000 sims): median %d, 95th pct %d, 99.9th %d' %
      (np.median(sims), np.percentile(sims, 95), np.percentile(sims, 99.9)))
# histogram of dip times in 0.5 d bins with distinct stars
h = {}
for r in rows:
    b = np.floor(r['t'] / 0.5) * 0.5
    h.setdefault(b, set()).add(r['tic'])
print('0.5-d bins with dips from >=3 distinct stars:', sorted([(b, len(s)) for b, s in h.items() if len(s) >= 3]))
print('dip times sorted (tic,t,snr,match):')
for r in sorted(rows, key=lambda r: r['t']):
    print(f"   {r['t']:.3f} {r['tic']} snr {r['snr']:.1f} {r['dur']:.0f}h match={int(r['match'])} gap={int(r['near_gap'])} dedge={r['d_orbit_edge']:.2f} ddump={r['d_dump']:.2f}")

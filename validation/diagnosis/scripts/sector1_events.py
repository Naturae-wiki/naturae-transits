# Sector-1 timeline: orbit segments, gaps > 0.5 h, and quality-flag events (momentum dumps etc.), from one star.
from lib import *
r = load_raw(24265684, 1)
t, q = r['time'], r['quality']
T, F, E = load_clean(24265684, 1)
print('clean segments (>0.5 d gaps):', [(round(a, 3), round(b, 3)) for a, b in segments(T)])
print('gaps > 0.5 h:', [(round(a, 3), round(b - a, 3)) for a, b in gaps(T)])
bits = {}
for b in range(16):
    k = (q & (1 << b)) > 0
    if k.any():
        bits[1 << b] = (int(k.sum()), np.round(t[k][:40], 3).tolist())
for b, (n, ts) in bits.items():
    print('bit', b, 'n', n, ts[:25])
dump = t[(q & 32) > 0]
# group consecutive flagged cadences
grp = []
for x in dump:
    if not grp or x - grp[-1][-1] > 0.1: grp.append([x])
    else: grp[-1].append(x)
md = [float(np.mean(g)) for g in grp if np.isfinite(np.mean(g))]
print('momentum dumps (bit 32):', np.round(md, 3).tolist())
json.dump(dict(dumps=md, segments=segments(T), gaps=gaps(T)), open('sector1_events.json', 'w'))

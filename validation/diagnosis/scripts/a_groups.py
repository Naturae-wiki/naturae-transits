# Question A: noise ratios by group (20 quiet stars without signal, 21 with, 100 planet hosts).
from lib import *
N = json.load(open('noise.json'))
groups = {'20 no-signal': [N[f"{c['tic']}_1"] for c in quiet() if not c['periodic']],
          '21 with signal': [N[f"{c['tic']}_1"] for c in quiet() if c['periodic']],
          '100 planet hosts': [N[f"{s['tic']}_{s['sector']}"] for s in planets()]}
def q(v): v = np.array(v); return f'{np.median(v):.2f} [{np.percentile(v,10):.2f}-{np.percentile(v,90):.2f}]'
print('median [10th-90th pct]')
for g, v in groups.items():
    print(g, '| point/err', q([x['r_pt'] for x in v]), '| beta 1h', q([x['beta']['1'] for x in v]), '3h', q([x['beta']['3'] for x in v]), '6h', q([x['beta']['6'] for x in v]),
          '| F 1h', q([x['F_bin']['1'] for x in v]), '3h', q([x['F_bin']['3'] for x in v]), '6h', q([x['F_bin']['6'] for x in v]))

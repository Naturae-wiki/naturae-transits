# Options: false alarms versus recovery for each pipeline variant and reporting rule.
import sys
from lib import *
TR = inject()['trials']
PL = {s['tic']: s for s in planets()}


def two_event_ok(events, cover=0.5, ratio=0.5):
    ev = [x for x in events if x['n'] > 0 and x['cover'] >= cover]
    if len(ev) < 2:
        return False
    ev.sort(key=lambda x: -x['snr'])
    return ev[0]['depth'] > 0 and ev[1]['depth'] / ev[0]['depth'] >= ratio


def signal(r, mode, drule):
    """Reported periodic signal under a reporting mode: (period, t0, dur) or None."""
    if mode == 'white':
        p, ev, ok = r['peak'], r['events'], r['peak']['snr'] >= 7.1
    else:
        p, ev, ok = r['peak_na'], r['events_na'], r['peak_na']['snr_na'] >= 7.1
    if ok and drule:
        ok = two_event_ok(ev)
    return (p['period'], p['t0'], p['duration']) if ok else None


def matches(sig, t):
    return sig is not None and ((t - sig[1] + sig[2] / 2) % sig[0]) < sig[2]


def evaluate(V):
    stars = {(r['tic'], r['sector']): r for r in V if r['kind'] == 'star'}
    trials = {r['i']: r for r in V if r['kind'] == 'trial'}
    out = {}
    for mode in ['white', 'noise-aware']:
        for drule in [False, True]:
            key = f"{mode}{' + two-event rule' if drule else ''}"
            dk = 'dips' if mode == 'white' else 'dips_na'
            q = [stars[(c['tic'], 1)] for c in quiet()]
            sigs = [signal(r, mode, drule) for r in q]
            n_dips = sum(len(r[dk]) for r in q)
            n_dips_nm = sum(sum(not matches(s, d['t0']) for d in r[dk]) for r, s in zip(q, sigs))
            rec = []
            for s in planets():
                r = stars[(s['tic'], s['sector'])]
                sg = signal(r, mode, drule)
                rec.append(sg is not None and abs(sg[0] - s['period_days']) / s['period_days'] <= 0.01)
            lost2 = {tic: rec[[s['tic'] for s in planets()].index(tic)] for tic in (9989136, 17385917)}
            inj = {}
            for dep in (500.0, 1000.0):
                for P in (1.0, 3.0, 7.0, 12.0):
                    ks = [i for i, x in enumerate(TR) if x['kind'] == 'periodic' and x['depth_ppm'] == dep and x['period_days'] == P]
                    n = 0
                    for i in ks:
                        sg = signal(trials[i], mode, drule)
                        n += sg is not None and abs(sg[0] - P) / P <= 0.01
                    inj[f'{dep:.0f}/{P:.0f}'] = n
            sing = [i for i, x in enumerate(TR) if x['kind'] == 'single']
            dip_rec = {}
            for dep in (1000.0, 2000.0, 5000.0):
                dip_rec[dep] = sum(any(abs(d['t0'] - TR[i]['t_inj']) <= 0.05 for d in trials[i][dk]) for i in sing if TR[i]['depth_ppm'] == dep)
            spur = sum(signal(trials[i], mode, drule) is not None for i in sing)
            out[key] = dict(q_periodic=sum(s is not None for s in sigs), q_dips=n_dips, q_dips_nm=n_dips_nm,
                            q_stars_with_dips=sum(1 for r in q if r[dk]),
                            planets=sum(rec), lost2=lost2, inj=inj, inj_total=sum(inj.values()), dip_rec=dip_rec, spur=spur)
    return out


if __name__ == '__main__':
    names = sys.argv[1:] or ['base', 'edge05', 'w05edge05']
    for n in names:
        f = f'var_{n}.json'
        if not os.path.exists(f):
            continue
        V = json.load(open(f))
        print(f'===== variant {n}')
        for k, o in evaluate(V).items():
            print(f"  {k:32s} quiet: periodic {o['q_periodic']:2d}/41, dips {o['q_dips']:3d} ({o['q_dips_nm']:3d} not in a transit, on {o['q_stars_with_dips']:2d} stars) | "
                  f"planets {o['planets']:3d}/100 (9989136 {int(o['lost2'][9989136])}, 17385917 {int(o['lost2'][17385917])}) | "
                  f"inj 500/1000 ppm {o['inj_total']:3d}/160 {o['inj']} | single dips {o['dip_rec']} | single->periodic {o['spur']}/60")

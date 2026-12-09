# Runs the Python replicas on every star and every injection trial; saves batch_stars.json, batch_inject.json.
import json, sys
from multiprocessing import Pool
from lib import *
import blspy, engine_py
from validate_inject import trapezoid_periodic, trapezoid_single

def summarize(t, f, e):
    peak, per, _ = blspy.search(t, f, e)
    ev = engine_py.events(t, f, e, peak['period'], peak['t0'], peak['duration'])
    return dict(peak=peak, per_dur={str(m): v for m, v in per.items()}, events=ev,
                dips=engine_py.dips(t, f, e), baseline=float(t[-1] - t[0]))

def star(job):
    tic, sec = job
    t, f, e = load_clean(tic, sec)
    return f'{tic}_{sec}', summarize(t, f, e)

def trial(i):
    x = TRIALS[i]
    r = load_raw(x['tic'], 1)
    t_all = r['time']; f = r['flux'].copy()
    if x['kind'] == 'periodic':
        f *= trapezoid_periodic(t_all, x['period_days'], x['t_inj'], x['duration_days'], x['depth_ppm'] * 1e-6)
    else:
        f *= trapezoid_single(t_all, x['t_inj'], x['duration_days'], x['depth_ppm'] * 1e-6)
    t, fl, e, _ = clean_py(t_all, f, r['err'], r['quality'])
    s = summarize(t, fl, e)
    s['index'] = x['index']; s['tic'] = x['tic']; s['i'] = i
    return s

def conv(o):
    if isinstance(o, dict): return {k: conv(v) for k, v in o.items()}
    if isinstance(o, list): return [conv(v) for v in o]
    if isinstance(o, (np.floating,)): return float(o)
    if isinstance(o, (np.integer,)): return int(o)
    return o

TRIALS = inject()['trials']
if __name__ == '__main__':
    what = sys.argv[1]
    with Pool(10) as pool:
        if what == 'stars':
            jobs = [(c['tic'], 1) for c in quiet()] + [(s['tic'], s['sector']) for s in planets()]
            res = {}
            for k, (key, v) in enumerate(pool.imap_unordered(star, jobs)):
                res[key] = v; print(k, flush=True)
            json.dump(conv(res), open('batch_stars.json', 'w'))
        else:
            res = []
            for k, v in enumerate(pool.imap_unordered(trial, range(len(TRIALS)))):
                res.append(v); print(k, flush=True)
            res.sort(key=lambda v: v['i'])
            json.dump(conv(res), open('batch_inject.json', 'w'))
    print('done', what)

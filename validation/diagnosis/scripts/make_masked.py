# Question F: copies of the FITS files with the first periodic signal's transits marked bad
# (QUALITY |= 1<<20, a bit SPOC does not use), so the unchanged engine can run a second pass.
import shutil, sys
from astropy.io import fits
from lib import *
SCALE = float(sys.argv[1]) if len(sys.argv) > 1 else 1.5
out = f'{HERE}/masked_{SCALE}'
jobs = [(c['tic'], 1, c['periodic']) for c in quiet()] + [(s['tic'], s['sector'], s['signal']) for s in planets()]
n = 0
for tic, sec, sig in jobs:
    if not sig: continue
    src = FILES[f'{tic}_{sec}']
    os.makedirs(f'{out}/{tic}', exist_ok=True)
    dst = f'{out}/{tic}/' + os.path.basename(src)
    shutil.copy(src, dst)
    with fits.open(dst, mode='update') as h:
        d = h[1].data
        t = np.array(d['TIME'], float)
        m = np.isfinite(t) & in_transit(np.nan_to_num(t), sig['period_days'], sig['t0_btjd'], sig['duration_days'], SCALE)
        q = np.array(d['QUALITY'])
        q[m] |= (1 << 20)
        d['QUALITY'] = q
    n += 1
print('masked files', n, 'scale', SCALE)

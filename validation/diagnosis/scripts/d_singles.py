# Question D: what the other epoch(s) of the 58 spurious periodic signals from one injected dip are.
from lib import *
TR = inject()['trials']; BI = json.load(open('batch_inject.json'))
T0, _, _ = load_clean(24265684, 1)
cats = {}
rows = []
for k, x in enumerate(TR):
    g = x['run']['signal']
    if x['kind'] != 'single' or not g: continue
    ev = [y for y in BI[k]['events'] if y['n'] > 0]
    main = min(ev, key=lambda y: abs(y['centre'] - x['t_inj']))
    others = [y for y in ev if y is not main]
    best_other = max(others, key=lambda y: y['snr']) if others else None
    snr_main = main['snr']
    if best_other is None: c = 'no other epoch with data'
    elif best_other['cover'] < 0.5: c = 'other epoch(s) only partly covered (<50 %)'
    else: c = 'other epoch covered; its depth/main < 0.5' if best_other['depth'] / main['depth'] < 0.5 else 'other epoch covered; similar depth'
    cats.setdefault(c, []).append(k)
    rows.append((g['period_days'], g['snr'], snr_main, best_other and best_other['snr'], best_other and best_other['cover'], best_other and best_other['depth'] / main['depth'], 'OddEvenMismatch' in g['flags']))
for c, v in cats.items(): print(f'{c:50s} {len(v)}')
r = np.array([[a if a is not None else np.nan for a in row] for row in rows], float)
print('periodic snr / main-event snr: median %.2f range %.2f-%.2f' % (np.median(r[:, 1] / r[:, 2]), np.min(r[:, 1] / r[:, 2]), np.max(r[:, 1] / r[:, 2])))
print('other-epoch snr: median %.1f, IQR %.1f-%.1f, max %.1f' % (np.nanmedian(r[:, 3]), np.nanpercentile(r[:, 3], 25), np.nanpercentile(r[:, 3], 75), np.nanmax(r[:, 3])))
print('other/main depth ratio: median %.2f, max %.2f' % (np.nanmedian(r[:, 5]), np.nanmax(r[:, 5])))
print('periods: ', np.round(np.sort(r[:, 0]), 2))
# where would the white-noise null put the combined snr? the main event alone scores snr_main; adding an epoch of
# zero depth with equal weight would give snr_main/sqrt(2)

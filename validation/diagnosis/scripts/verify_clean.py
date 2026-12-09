# Check the Python copy of clean_sector against the engine's `dump`.
from lib import *
for tic, sec in [(24265684, 1), (8196285, 1), (1003831, 8)]:
    r = load_raw(tic, sec)
    t, f, e, _ = clean_py(r['time'], r['flux'], r['err'], r['quality'])
    T, F, E = load_clean(tic, sec)
    print(tic, len(t), len(T), np.max(np.abs(t - T)) if len(t) == len(T) else 'len differs',
          np.max(np.abs(f - F)) if len(t) == len(T) else '', np.max(np.abs(e / E - 1)) if len(t) == len(T) else '')

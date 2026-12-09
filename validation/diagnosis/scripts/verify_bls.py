# Check blspy against the engine's reported peak on a few stars.
import json, subprocess, time
from lib import *
import blspy
for tic, sec in [(24265684, 1), (8195886, 1), (24706359, 1)]:
    t, f, e = load_clean(tic, sec)
    t1 = time.time()
    peak, per, _ = blspy.search(t, f, e)
    rep = json.loads(subprocess.run([BIN, 'analyze', FILES[f'{tic}_{sec}']], capture_output=True, text=True).stdout)
    eng = rep['periodic'][0] if rep['periodic'] else None
    print(tic, 'py', {k: round(v, 6) for k, v in peak.items()}, '%.1fs' % (time.time() - t1))
    print('      engine', eng and {k: round(eng[k], 6) for k in ['period_days', 't0_btjd', 'duration_days', 'depth', 'snr']})

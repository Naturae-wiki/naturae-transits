"""Markdown table of the 14 escaped binaries (engine 0.4 numbers, measured features).
Run after b04_diag.py and b04_features.py: ./py b04_table.py > /tmp/bin04/table.md"""
import json, sys, os
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from b04_lib import OUT, ESCAPED, binaries_record

stars = json.load(open(OUT + '/stars.json'))
feat = json.load(open('/tmp/bin04/features.json'))
recs = binaries_record()

print('| TIC | s | P_cat d | class | engine P d | dur h | depth | snr / snr_white | F / Fv | odd_even | sec (0.5) | events | flags | sector F | best box elsewhere: phase, snr_white/Fv (loo) | pre-detrending modulation: amp, corr |')
print('|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|')
for tic in ESCAPED:
    s = stars[str(tic)]
    r = recs[tic]
    sig = s['engine_signal']
    f = feat.get(f'bin:{tic}')
    if sig:
        e = (f"{sig['period_days']:.4f} | {sig['duration_days']*24:.2f} | {sig['depth']:.4f} (max ev {sig['max_event_depth']:.4f}) | "
             f"{sig['snr']:.1f} / {sig['snr_white']:.0f} | {sig['noise_factor']:.1f} / {sig['vetting_noise_factor']:.1f} | "
             f"{sig['odd_even_sigma']:.2f} | {sig['secondary_snr']:.2f} | {sig['n_transits']} | {','.join(sig['flags']) or 'none'}")
        x = f"{f['sec_any_loo_phase']:.2f}, {f['sec_any_loo']:.1f}" if f else ''
        m = f"{f['mod_amp']:.4f}, {f['mod_corr']:.2f}" if f else ''
    else:
        w = s['weak_peak']
        lab = 'label' if s['engine_variables'] else 'no label'
        e = (f"none (white peak {w['period_days']:.2f} d, snr_white {w['snr_white']:.0f}; {lab}) | | "
             f"(at P_cat: {s['primary_depth_clean']:.4f}) | | | | | | ")
        x = f"{s['sec_any_phase']:.2f}, white {s['sec_any_snrw']:.1f}"
        m = ''
    print(f"| {tic} | {s['sector']} | {s['P_cat']:.4f} | {s['classification']} | {e} | {s['F_sector']:.1f} | {x} | {m} |")

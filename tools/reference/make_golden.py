# /// script
# requires-python = ">=3.10"
# dependencies = ["astropy", "numpy"]
# ///
"""Reference values for the Rust engine, computed with astropy.

Run from the repository root:
  uv run tools/reference/make_golden.py fits
  uv run tools/reference/make_golden.py bls <TIC> <SECTOR>

`bls` reads validation/data/<TIC>_s<SECTOR>.csv (made by `naturae-transits
dump`) and the engine's period grid (from `naturae-transits grid`), runs
astropy's BoxLeastSquares and writes
crates/transit-core/tests/golden/bls_<TIC>_s<SECTOR>.json.
"""
import hashlib
import json
import subprocess
import sys

import numpy as np
from astropy.io import fits

FIXTURE = "crates/transit-core/tests/fixtures/pimen_s0001_lc.fits"
OUT = "crates/transit-core/tests/golden/pimen_s0001.json"


def hx(value):
    # float32 columns are widened to float64 exactly, as the Rust reader does.
    v = float(value)
    return "nan" if v != v else v.hex()


def make_fits():
    with fits.open(FIXTURE) as hdul:
        tic = int(hdul[0].header["TICID"])
        sector = int(hdul[0].header["SECTOR"])
        d = hdul[1].data
        n = len(d)
        rows = {}
        for i in (0, 1000, n - 1):
            rows[str(i)] = {
                "time": hx(np.float64(d["TIME"][i])),
                "pdcsap_flux": hx(np.float32(d["PDCSAP_FLUX"][i])),
                "pdcsap_flux_err": hx(np.float32(d["PDCSAP_FLUX_ERR"][i])),
                "quality": hx(np.float64(d["QUALITY"][i])),
            }
        out = {
            "tic": tic,
            "sector": sector,
            "n_rows": n,
            "n_quality_zero": int(np.sum(d["QUALITY"] == 0)),
            "rows": rows,
        }
    with open(OUT, "w") as f:
        json.dump(out, f, indent=2)
        f.write("\n")


BIN_MINUTES = 20
DURATION_BINS = [3, 4, 6, 9, 12, 18]
MAX_DUTY_CYCLE = 0.15  # the engine's cap; astropy has none


def make_bls(tic, sector):
    from astropy.timeseries import BoxLeastSquares

    csv_path = f"validation/data/{tic}_s{sector}.csv"
    with open(csv_path, "rb") as f:
        raw = f.read()
    digest = hashlib.sha256(raw).hexdigest()
    t, y, dy = np.loadtxt(csv_path, delimiter=",", skiprows=1, unpack=True)
    baseline = t[-1] - t[0]
    grid = subprocess.run(
        ["target/debug/naturae-transits", "grid", "--baseline", repr(float(baseline))],
        check=True,
        capture_output=True,
        text=True,
    ).stdout.split()
    periods = np.array([float(x) for x in grid])
    model = BoxLeastSquares(t, y, dy)
    best = None
    for bins in DURATION_BINS:
        duration = bins * BIN_MINUTES / 1440
        # Same rule as the engine: m <= 0.15 * nb, nb = floor(P / bin width).
        nb = np.floor(periods / (BIN_MINUTES / 1440))
        subset = periods[bins <= MAX_DUTY_CYCLE * nb]
        if len(subset) == 0:
            continue
        r = model.power(subset, [duration], objective="snr", oversample=3)
        k = int(np.argmax(r.depth_snr))
        if best is None or r.depth_snr[k] > best["depth_snr"]:
            best = {
                "period": float(r.period[k]),
                "depth": float(r.depth[k]),
                "depth_snr": float(r.depth_snr[k]),
                "duration": float(r.duration[k]),
            }
    out = {"tic": int(tic), "sector": int(sector), "csv_sha256": digest, **best}
    path = f"crates/transit-core/tests/golden/bls_{tic}_s{sector}.json"
    with open(path, "w") as f:
        json.dump(out, f, indent=2)
        f.write("\n")
    print(path, out)


if __name__ == "__main__":
    if len(sys.argv) == 2 and sys.argv[1] == "fits":
        make_fits()
    elif len(sys.argv) == 4 and sys.argv[1] == "bls":
        make_bls(sys.argv[2], sys.argv[3])
    else:
        sys.exit("usage: make_golden.py fits | bls <TIC> <SECTOR>")

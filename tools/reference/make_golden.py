# /// script
# requires-python = ">=3.10"
# dependencies = ["astropy", "numpy"]
# ///
"""Reference values for the Rust engine, computed with astropy.

Run from the repository root:  uv run tools/reference/make_golden.py fits
"""
import json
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


if __name__ == "__main__":
    if len(sys.argv) == 2 and sys.argv[1] == "fits":
        make_fits()
    else:
        sys.exit("usage: make_golden.py fits")

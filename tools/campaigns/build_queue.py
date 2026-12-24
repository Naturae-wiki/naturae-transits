#!/usr/bin/env python3
"""Build one queued campaign batch: every bright, unflagged star of a whole TESS sector.

Recipe (the one of campaigns/tess-s80-bright, on a whole sector instead of the first 200 stars):

1. Candidates: every TIC with a 2-minute light curve (key ending `-s_lc.fits`, not fast-lc) in the
   paginated listing https://stpubdata.s3.amazonaws.com/?list-type=2&prefix=tess/public/tid/s00NN/,
   in listing key order.
2. Rejected when the TIC is in the NASA Exoplanet Archive `toi` table (fetched once per run).
3. Rejected when TESSMAG (primary FITS header of the light curve) is missing or > 10. The header is read
   with HTTP Range requests only, never the whole file. A header that cannot be read after retries is
   left out and counted.
   A TIC above 9999999999 is left out and counted too: the volunteer protocol does not take it (MAX_TIC in
   crates/transit-protocol). Such ids are added targets, not always stars: 10005000001 is the core of M31.
4. No filter on any engine result; no engine is run here.

Writes campaigns/queue/tess-sNN-bright/{stars.csv,README.md,tess-sNN-bright-1.json} and adds the batch to
campaigns/queue/INDEX (or refreshes its digest). The campaign file is built by the repository's CLI
(`naturae campaign build ... --public`). Nothing is uploaded anywhere.

Usage:
    python3 tools/campaigns/build_queue.py --sector 81 [--cache DIR] [--jobs 16] [--toi-csv FILE]

Python 3 standard library only. Network reads are cached under --cache (default: a temp dir), so a run
that is interrupted can be started again and only fetches what is missing.
"""

import argparse
import concurrent.futures as cf
import csv
import datetime as dt
import hashlib
import io
import json
import os
import random
import re
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
import xml.etree.ElementTree as ET

BUCKET = "https://stpubdata.s3.amazonaws.com"
TOI_URL = "https://exoplanetarchive.ipac.caltech.edu/TAP/sync?query=select+tid+from+toi&format=csv"
RESERVED = {1, 14, 27, 40} | set(range(90, 100))
TMAG_MAX = 10.0
MAX_TIC = 9_999_999_999  # transit-protocol's MAX_TIC
ENGINE = "transit-core 0.5.0"
BLOCK = 2880
FIRST_RANGE = 3 * BLOCK  # bytes=0-8639
MAX_HEADER = 20 * BLOCK
UA = "naturae-transits-campaign-queue/1"

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))


def log(*a):
    print(*a, file=sys.stderr, flush=True)


def http_get(url, headers=None, tries=8, timeout=60):
    """GET with retries and exponential backoff (the network drops often)."""
    h = {"User-Agent": UA}
    h.update(headers or {})
    last = None
    for i in range(tries):
        try:
            req = urllib.request.Request(url, headers=h)
            with urllib.request.urlopen(req, timeout=timeout) as r:
                return r.status, r.read()
        except urllib.error.HTTPError as e:
            last = e
            if e.code in (403, 404, 416):
                raise
        except Exception as e:  # connection reset, timeout, DNS, ...
            last = e
        time.sleep(min(60, (2 ** i) * 0.5) + random.random())
    raise RuntimeError(f"giving up on {url}: {last}")


# ---------------------------------------------------------------- 1. candidates

def list_sector(sector, cache):
    prefix = f"tess/public/tid/s{sector:04d}/"
    pages_dir = os.path.join(cache, f"listing-s{sector:04d}")
    os.makedirs(pages_dir, exist_ok=True)
    ns = {"s": "http://s3.amazonaws.com/doc/2006-03-01/"}
    keys, token, page = [], None, 0
    while True:
        path = os.path.join(pages_dir, f"{page:05d}.xml")
        if os.path.exists(path):
            with open(path, "rb") as f:
                body = f.read()
        else:
            q = {"list-type": "2", "prefix": prefix}
            if token:
                q["continuation-token"] = token
            _, body = http_get(f"{BUCKET}/?{urllib.parse.urlencode(q)}")
            ET.fromstring(body)  # only cache a page that parses
            with open(path + ".tmp", "wb") as f:
                f.write(body)
            os.replace(path + ".tmp", path)
        root = ET.fromstring(body)
        keys += [c.find("s:Key", ns).text for c in root.findall("s:Contents", ns)]
        trunc = (root.findtext("s:IsTruncated", default="false", namespaces=ns) == "true")
        token = root.findtext("s:NextContinuationToken", default=None, namespaces=ns)
        page += 1
        if not trunc or not token:
            break
    log(f"s{sector}: {len(keys)} keys in {page} listing pages")
    cands, seen = [], set()
    pat = re.compile(rf"-s{sector:04d}-(\d{{16}})-\d+-s_lc\.fits$")
    for k in keys:
        m = pat.search(k)
        if not m:
            continue  # tp, fast-lc, fast-tp, dv, ...
        tic = int(m.group(1))
        if tic in seen:
            continue
        seen.add(tic)
        cands.append((tic, k))
    return cands


# ---------------------------------------------------------------- 2. TOI table

def load_toi(cache, toi_csv=None):
    if toi_csv:
        with open(toi_csv, "rb") as f:
            body = f.read()
        when = dt.datetime.fromtimestamp(os.path.getmtime(toi_csv), dt.timezone.utc)
    else:
        path = os.path.join(cache, "toi.csv")
        if not os.path.exists(path):
            _, body = http_get(TOI_URL, timeout=120)
            with open(path + ".tmp", "wb") as f:
                f.write(body)
            os.replace(path + ".tmp", path)
        with open(path, "rb") as f:
            body = f.read()
        when = dt.datetime.fromtimestamp(os.path.getmtime(path), dt.timezone.utc)
    rows = list(csv.DictReader(io.StringIO(body.decode())))
    tids = {int(r["tid"]) for r in rows if r.get("tid", "").strip()}
    if len(rows) < 1000:
        raise SystemExit(f"TOI table looks wrong: {len(rows)} rows")
    return tids, len(rows), when.strftime("%Y-%m-%d")


# ---------------------------------------------------------------- 3. TESSMAG

def read_tessmag(key, cache_dir):
    """TESSMAG of one light curve, or raise. Caches the header bytes."""
    path = os.path.join(cache_dir, os.path.basename(key) + ".hdr")
    if os.path.exists(path):
        with open(path, "rb") as f:
            hdr = f.read()
    else:
        end = FIRST_RANGE
        while True:
            status, hdr = http_get(f"{BUCKET}/{key}", {"Range": f"bytes=0-{end - 1}"}, tries=6, timeout=45)
            if len(hdr) > end:  # server ignored Range: keep only what we asked for
                hdr = hdr[:end]
            if _has_end(hdr) or len(hdr) < end or end >= MAX_HEADER:
                break
            end *= 2
        if not _has_end(hdr):
            raise RuntimeError("no END card")
        with open(path + ".tmp", "wb") as f:
            f.write(hdr)
        os.replace(path + ".tmp", path)
    return _tessmag(hdr)


def _has_end(hdr):
    return any(hdr[i:i + 8] == b"END     " for i in range(0, len(hdr) - 79, 80))


def _tessmag(hdr):
    tmag = None
    for i in range(0, len(hdr) - 79, 80):
        card = hdr[i:i + 80].decode("ascii", "replace")
        kw = card[:8].strip()
        if kw == "END":
            return tmag
        if kw == "TESSMAG" and card[8:10] == "= ":
            val = card[10:].split("/")[0].strip()
            try:
                tmag = float(val)
            except ValueError:
                tmag = None
    raise RuntimeError("no END card")


def tmag_text(v):
    # The same text as Rust's f64 Display for values like 9.01589966 (shortest round-trip).
    return repr(v)


# ---------------------------------------------------------------- outputs

def write_stars(path, sector, kept, n):
    now = dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%d")
    big = (f"# Left out, TIC above {MAX_TIC} (outside the volunteer protocol): {', '.join(map(str, n['out_of_range']))}.\n"
           if n["out_of_range"] else "")
    with open(path, "w") as f:
        f.write(
            f"# Unfiltered bright stars without a TOI, whole sector {sector}. Built by tools/campaigns/build_queue.py on {now} (UTC).\n"
            f"# Candidates: TIC ids with a 2-minute light curve (*-s_lc.fits, no fast-lc) in sector {sector}, in key (= TIC)\n"
            f"#   order of the paginated bucket listing {BUCKET}/?list-type=2&prefix=tess/public/tid/s{sector:04d}/;\n"
            f"# Rejected, in this order, when:\n"
            f"#   the tid is in the NASA Exoplanet Archive `toi` table (select tid from toi: {n['toi_rows']} rows, {n['toi_distinct']} distinct tid, fetched {n['toi_date']});\n"
            f"#   TESSMAG (primary header keyword of the file, read with HTTP Range requests) is missing or > 10.\n"
            f"# No filter on any engine result; no engine was run. A file whose header could not be read: left out, counted.\n"
            f"# Candidates: {n['candidates']}. Rejected: in TOI table {n['rej_toi']}, TESSMAG > 10 {n['rej_faint']}, no TESSMAG {n['rej_missing']}. Unreadable: {n['unreadable']}.\n"
            f"{big}"
            f"# Kept: {n['kept']} stars. Rows in listing order. Column tmag: TESSMAG parsed as f64.\n"
        )
        f.write("tic,sector,tmag\n")
        for tic, tmag in kept:
            f.write(f"{tic},{sector},{tmag_text(tmag)}\n")


README = """# Queued campaign: bright stars of sector {sector} without a TOI

Built on {date} by `tools/campaigns/build_queue.py --sector {sector}`. The method is the one of the first public campaign (`campaigns/tess-s80-bright/README.md`), fixed before the list was built, on the whole sector instead of the first 200 accepted stars. Nothing in the method was changed after looking at the numbers.

## What it is for

One batch of the campaign queue (`docs/campaign-feed.md`, `campaigns/queue/INDEX`), for engine `transit-core 0.5.0`. It searches stars that nobody has flagged yet. A signal it finds is a signal, not a planet: it goes to a person.

## How the stars are chosen

1. **Sector {sector}**. Not a validation sector (14, 27, 40) and not reserved (1, 90 to 99). Its 2-minute light curves are in the public TESS bucket.
2. **Candidates**: the TIC ids with a 2-minute light curve (`*-s_lc.fits`, not `fast-lc`) in sector {sector}, in the key order of the bucket listing `{bucket}/?list-type=2&prefix=tess/public/tid/s{sector04}/` (paginated with the continuation token). A star is a candidate only if its light curve is there, so every (star, sector) of the campaign has one.
3. **Rejected**, in this order: the TIC is in the NASA Exoplanet Archive `toi` table (already flagged); `TESSMAG` (primary header of the light-curve file) is missing or above 10 (bright stars: the injection test of the validation used such stars). The header is read with HTTP Range requests (`bytes=0-8639`, longer if the `END` card is not in it), never the whole file. A file whose header cannot be read after retries is left out and counted.
4. **No filter on the engine's result.** No engine is run here.
5. **Every accepted star** of the sector, in listing order.

Then `naturae campaign build --public --copies 2 --verify-permille 100 --deadline-hours 48` (sector of each line, no `--all-sectors`).

**Difference from `tess-s80-bright-1`: no per-star engine records.** For sector 80, `validate field` downloaded and analysed every accepted star to write `records.json`, which the volunteers' agreed results can be compared with. For a whole sector that would mean about {kept} full downloads (2 MB each), so it was not done. The checks that remain: the light curve of every star is in the listing, and its header was read.

## Files

- `stars.csv`: the stars, `tic,sector,tmag`, with the recipe and the numbers in its header.
- `tess-s{sector}-bright-1.json`: the campaign file, **not uploaded**. It is loaded by the site from `campaigns/queue/INDEX` once merged, or by hand with `docs/compute-runbook.md`, stage 4.

## Numbers

- **Candidates**: {candidates} TIC ids with a 2-minute light curve in sector {sector}.
- **Rejected, in TOI table**: {rej_toi} (`select tid from toi`: {toi_rows} rows, {toi_distinct} distinct TIC, fetched {toi_date}).
- **Rejected, TESSMAG above 10**: {rej_faint}. **No TESSMAG**: {rej_missing}.
- **Unreadable** (header not read after retries): {unreadable}{unreadable_list}.
{big}- **Kept: {kept} stars**, each with its sector-{sector} 2-minute light curve; the campaign file names sector {sector} for each.
- Campaign file: `transit-core 0.5.0`, default parameters, copies 2, `verify_permille` 100, 48 hours, public (`experimental: false`), {kept} tasks, {size} bytes, SHA-256 `{sha}`.

What to expect: in proportion to the 200 stars of sector 80 (17 periodic signals, 9 without a binary flag), roughly {exp_sig} periodic signals, most of them binaries, variables or instrumental. Each needs a person; the verifier's load scales with the batch.
"""


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--sector", type=int, required=True)
    ap.add_argument("--cache", default=os.path.join(tempfile.gettempdir(), "naturae-queue-cache"))
    ap.add_argument("--jobs", type=int, default=16)
    ap.add_argument("--toi-csv", help="use this TOI table instead of fetching it")
    ap.add_argument("--no-build", action="store_true", help="stop after stars.csv")
    a = ap.parse_args()
    s = a.sector
    if s in RESERVED or s < 1:
        raise SystemExit(f"sector {s} is refused: 1, 14, 27, 40 (validation) and 90-99 (reserved)")

    os.makedirs(a.cache, exist_ok=True)
    tids, toi_rows, toi_date = load_toi(a.cache, a.toi_csv)
    log(f"TOI: {toi_rows} rows, {len(tids)} distinct tid, {toi_date}")
    cands = list_sector(s, a.cache)
    log(f"s{s}: {len(cands)} candidates")

    rej_toi = [(t, k) for t, k in cands if t in tids]
    todo = [(t, k) for t, k in cands if t not in tids]
    hdr_dir = os.path.join(a.cache, f"headers-s{s:04d}")
    os.makedirs(hdr_dir, exist_ok=True)

    results = {}

    def one(tk):
        t, k = tk
        try:
            return t, ("ok", read_tessmag(k, hdr_dir))
        except Exception as e:
            return t, ("err", str(e))

    done = 0
    with cf.ThreadPoolExecutor(a.jobs) as ex:
        for t, r in ex.map(one, todo):
            results[t] = r
            done += 1
            if done % 500 == 0:
                log(f"  headers {done}/{len(todo)}")
    # A second, slower pass over the failures.
    failed = [(t, k) for t, k in todo if results[t][0] == "err"]
    if failed:
        log(f"retrying {len(failed)} failed headers")
        with cf.ThreadPoolExecutor(4) as ex:
            for t, r in ex.map(one, failed):
                results[t] = r

    kept, faint, missing, unread, big = [], 0, 0, [], []
    for t, _ in todo:
        st, v = results[t]
        if st == "err":
            unread.append((t, v))
        elif v is None:
            missing += 1
        elif v > TMAG_MAX:
            faint += 1
        elif t > MAX_TIC:
            big.append(t)
        else:
            kept.append((t, v))
    n = dict(candidates=len(cands), rej_toi=len(rej_toi), rej_faint=faint, rej_missing=missing,
             unreadable=len(unread), out_of_range=big, kept=len(kept), toi_rows=toi_rows, toi_distinct=len(tids), toi_date=toi_date)
    log(json.dumps(n))
    for t, e in unread:
        log(f"  unreadable TIC {t}: {e}")

    out = os.path.join(REPO, "campaigns", "queue", f"tess-s{s}-bright")
    os.makedirs(out, exist_ok=True)
    stars = os.path.join(out, "stars.csv")
    write_stars(stars, s, kept, n)
    if a.no_build:
        return

    name = f"tess-s{s}-bright-1"
    jpath = os.path.join(out, f"{name}.json")
    subprocess.run(["cargo", "run", "--release", "-q", "-p", "naturae-transits", "--bin", "naturae", "--",
                    "campaign", "build", "--name", name,
                    "--title", f"TESS sector {s}: bright stars nobody has flagged",
                    "--targets", stars, "--copies", "2", "--verify-permille", "100", "--deadline-hours", "48",
                    "--public", "--out", jpath], cwd=REPO, check=True)
    with open(jpath, "rb") as f:
        body = f.read()
    c = json.loads(body)
    assert c["name"] == name, c["name"]
    assert c["engine"] == ENGINE, c["engine"]
    assert c["experimental"] is False and c["copies"] == 2 and c["verify_permille"] == 100 and c["deadline_hours"] == 48
    assert len(c["tasks"]) == len(kept), (len(c["tasks"]), len(kept))
    assert [t["tic"] for t in c["tasks"]] == [t for t, _ in kept]
    assert all(t["sectors"] == [s] for t in c["tasks"])
    sha = hashlib.sha256(body).hexdigest()

    ul = ""
    if unread:
        ul = " (TIC " + ", ".join(str(t) for t, _ in unread[:30]) + (", ..." if len(unread) > 30 else "") + ")"
    big_line = (f"- **Left out, TIC above {MAX_TIC}** (outside the volunteer protocol; not always a star): "
                f"{len(big)} (TIC {', '.join(map(str, big))}).\n" if big else "")
    with open(os.path.join(out, "README.md"), "w") as f:
        f.write(README.format(sector=s, sector04=f"{s:04d}", bucket=BUCKET,
                              date=dt.datetime.now(dt.timezone.utc).strftime("%Y-%m-%d"),
                              size=len(body), sha=sha, unreadable_list=ul, big=big_line,
                              exp_sig=int(round(len(kept) * 17 / 200, -1)), **n))

    update_index(name, os.path.relpath(jpath, os.path.join(REPO, "campaigns", "queue")), sha)
    log(f"{name}: {len(kept)} tasks, {len(body)} bytes, sha256 {sha}")


INDEX_HEADER = """# Campaign queue. One line per batch, in load order:
#   <campaign name> <path of the campaign file, relative to this folder> <sha256 of that file>
# The site reads this file from the main branch when its open stars run low, takes the first batch
# whose name it has not loaded yet, checks the file's SHA-256 against this line, and loads it.
# A name it already has is skipped. The "name" inside each campaign file equals the name on its line. Lines starting with # are comments.
# Built by tools/campaigns/build_queue.py; see docs/campaign-feed.md.
"""


def update_index(name, rel, sha):
    path = os.path.join(REPO, "campaigns", "queue", "INDEX")
    lines = []
    if os.path.exists(path):
        with open(path) as f:
            lines = [l.rstrip("\n") for l in f if l.strip() and not l.startswith("#")]
    entry = f"{name} {rel} {sha}"
    for i, l in enumerate(lines):
        if l.split()[0] == name:
            lines[i] = entry
            break
    else:
        lines.append(entry)
    with open(path, "w") as f:
        f.write(INDEX_HEADER)
        for l in lines:
            f.write(l + "\n")


if __name__ == "__main__":
    main()

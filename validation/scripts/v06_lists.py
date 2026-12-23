#!/usr/bin/env python3
"""Builds the four held-out lists of engine 0.6 by the recipes of
docs/superpowers/specs/2026-12-22-engine-0.6-consecutive-sectors-design.md.

    python3 v06_lists.py planets|field|binaries OUT_DIR DATA_DIR

Standard library only. Lists the public TESS bucket and downloads the
2-minute light curves of the chosen stars into DATA_DIR/<tic>/.
"""
import csv, io, json, os, re, sys, time, urllib.parse, urllib.request, concurrent.futures as cf, datetime

BUCKET = "https://stpubdata.s3.amazonaws.com/"
MAX_SECTOR = 109  # highest numbered sector prefix with data (s1751 is not a sector)
TAP = "https://exoplanetarchive.ipac.caltech.edu/TAP/sync"
VIZIER = ("https://vizier.cfa.harvard.edu/viz-bin/asu-tsv?-source=J/ApJS/258/16/tess-ebs&-out.max=unlimited"
          "&-out=TIC&-out=m_TIC&-out=Per&-out=Tmag&-out=Sectors&-out=Morph")
TARGETS = os.path.join(os.path.dirname(__file__), "..", "targets")
UA = {"User-Agent": "naturae-validation"}


CACHE = None  # directory of cached bucket answers (set in main)


def get(url, headers=None, tries=8):
    import hashlib
    path = None
    if CACHE and url.startswith(BUCKET) and (headers or "?list-type" in url):
        path = os.path.join(CACHE, hashlib.sha256((url + repr(headers)).encode()).hexdigest())
        if os.path.exists(path):
            return open(path, "rb").read()
    b = fetch_url(url, headers, tries)
    if path:
        with open(path + ".part", "wb") as f:
            f.write(b)
        os.replace(path + ".part", path)
    return b


def fetch_url(url, headers, tries):
    for i in range(tries):
        try:
            req = urllib.request.Request(url, headers={**UA, **(headers or {})})
            with urllib.request.urlopen(req, timeout=60) as r:
                return r.read()
        except Exception:
            if i == tries - 1:
                raise
            time.sleep(min(30, 2 ** min(i, 5)))


def prefix(tic, sector):
    t = f"{tic:016d}"
    return f"tess/public/tid/s{sector:04d}/{t[0:4]}/{t[4:8]}/{t[8:12]}/{t[12:16]}/"


INDEX = None  # {sector: {tic: key}} of every 2-minute light curve, when built


def sector_listing(sector):
    """Every 2-minute light curve of a sector, {tic: key}, from the full
    paginated listing of its prefix (the same keys lc_key would find)."""
    out, token = {}, None
    while True:
        url = BUCKET + f"?list-type=2&prefix=tess/public/tid/s{sector:04d}/" + (("&continuation-token=" + urllib.parse.quote(token)) if token else "")
        x = get(url, tries=1000).decode()
        for key in re.findall(r"<Key>([^<]+)</Key>", x):
            if key.endswith("-s_lc.fits") and "fast-lc" not in key:
                out.setdefault(int(key.split("/")[-1].split("-")[2]), key)
        t = re.search(r"<NextContinuationToken>([^<]+)</NextContinuationToken>", x)
        if not t:
            return out
        token = t.group(1)


def build_index(data_dir, sectors):
    global INDEX
    INDEX = {}
    todo = [s for s in sectors if not os.path.exists(os.path.join(data_dir, f"index-{s}.json"))]
    with cf.ThreadPoolExecutor(24) as pool:
        for s, m in zip(todo, pool.map(sector_listing, todo)):
            json.dump({str(t): k for t, k in m.items()}, open(os.path.join(data_dir, f"index-{s}.json"), "w"))
    for s in sectors:
        INDEX[s] = {int(t): k for t, k in json.load(open(os.path.join(data_dir, f"index-{s}.json"))).items()}
    print(f"index: {sum(len(m) for m in INDEX.values())} light curves in {len(INDEX)} sectors", file=sys.stderr)


def lc_key(tic, sector):
    """Key of the star's 2-minute light curve in the sector, or None."""
    if INDEX is not None:
        return INDEX.get(sector, {}).get(tic)
    x = get(BUCKET + "?list-type=2&prefix=" + urllib.parse.quote(prefix(tic, sector))).decode()
    keys = [k for k in re.findall(r"<Key>([^<]+)</Key>", x) if k.endswith("-s_lc.fits") and "fast-lc" not in k]
    return keys[0] if keys else None


def sectors_with_lc(tic, sectors, pool):
    keys = dict(zip(sectors, pool.map(lambda s: lc_key(tic, s), sectors)))
    return {s: k for s, k in keys.items() if k}


def has_consecutive(sectors):
    s = sorted(sectors)
    return any(b == a + 1 for a, b in zip(s, s[1:]))


def download(key, data_dir, tic):
    d = os.path.join(data_dir, str(tic))
    os.makedirs(d, exist_ok=True)
    path = os.path.join(d, key.rsplit("/", 1)[1])
    if not os.path.exists(path):
        b = get(BUCKET + key)
        with open(path + ".part", "wb") as f:
            f.write(b)
        os.replace(path + ".part", path)
    return path


def toi_rows():
    q = "select tid,toi,tfopwg_disp,pl_orbper,pl_trandep,st_tmag from toi"
    rows = list(csv.DictReader(io.StringIO(get(TAP + "?" + urllib.parse.urlencode({"query": q, "format": "csv"})).decode())))
    return rows


def used_tics():
    out = set()
    for f in os.listdir(TARGETS):
        if f.endswith(".csv"):
            for line in open(os.path.join(TARGETS, f)):
                m = re.match(r"(\d+),", line)
                if m:
                    out.add(int(m.group(1)))
    return out


def today():
    return datetime.datetime.now(datetime.timezone.utc).strftime("%Y-%m-%d %H:%M UTC")


def planets(out_dir, data_dir):
    rows = toi_rows()
    count = {}
    for r in rows:
        count[r["tid"]] = count.get(r["tid"], 0) + 1
    sel = [r for r in rows if r["tfopwg_disp"] in ("CP", "KP") and r["pl_trandep"] and r["pl_orbper"] and r["st_tmag"]
           and float(r["pl_trandep"]) >= 1000 and 0.6 <= float(r["pl_orbper"]) <= 10 and float(r["st_tmag"]) < 12]
    step1 = len(sel)
    sel = [r for r in sel if count[r["tid"]] == 1]
    step2 = len(sel)
    sel.sort(key=lambda r: (int(r["tid"]), r["toi"]))
    cand = [r for r in sel if int(r["tid"]) > 393940766]
    kept, skipped = [], []
    with cf.ThreadPoolExecutor(16) as pool:
        for r in cand:
            tic = int(r["tid"])
            have = sectors_with_lc(tic, list(range(1, MAX_SECTOR + 1)), pool)
            print(f"planets: {tic} {sorted(have)}", file=sys.stderr, flush=True)
            if has_consecutive(have):
                kept.append((r, have))
                if len(kept) == 100:
                    break
            else:
                skipped.append((tic, sorted(have)))
    head = [f"# Planets E: held-out known planets for engine 0.6 (continuation after planets-d.csv). Built {today()} by validation/scripts/v06_lists.py.",
            "# 1-2. As planets-d.csv: NASA Exoplanet Archive TAP, table toi, tfopwg_disp in (CP,KP), pl_trandep>=1000, 0.6<=pl_orbper<=10,",
            f"#      st_tmag<12 -> {step1} rows; one planet per star (tid exactly once in the whole table: {len(rows)} rows, {len(count)} distinct tid) -> {step2} rows.",
            f"# 3. Stars with tid above 393940766 (last of planets-d), ascending: {len(cand)} candidates. For each, every sector 1..{MAX_SECTOR} with a",
            "#    2-minute light curve (key ending -s_lc.fits, no fast-lc) in https://stpubdata.s3.amazonaws.com/; kept if two of them are consecutive.",
            "#    (Read from one full listing of each prefix tess/public/tid/s0001/ .. s0109/, the same keys as listing each star's prefix.)",
            f"#    Kept {len(kept)} (the first 100, or all if fewer); skipped without consecutive sectors: {len(skipped)}.",
            "# Columns: sectors = every sector with a 2-minute file, separated by spaces; period_days, depth_ppm, tmag verbatim from the catalogue.",
            "tic,sectors,period_days,depth_ppm,tmag"]
    with open(os.path.join(out_dir, "planets-e.csv"), "w") as f:
        f.write("\n".join(head) + "\n")
        for r, have in kept:
            f.write(f"{r['tid']},{' '.join(map(str, sorted(have)))},{r['pl_orbper']},{r['pl_trandep']},{r['st_tmag']}\n")
    json.dump({str(r["tid"]): have for r, have in kept}, open(os.path.join(data_dir, "planets-e-keys.json"), "w"))
    print(f"planets E: {len(kept)} kept of {len(cand)} candidates")


def tessmag(key):
    b = get(BUCKET + key, {"Range": "bytes=0-28799"}).decode("latin-1")
    m = re.search(r"TESSMAG\s*=\s*([-+0-9.Ee]+)", b)
    return float(m.group(1)) if m else None


def v_key(tic):
    return lc_key(tic, 91)


def field(out_dir, data_dir):
    toi = {int(r["tid"]) for r in toi_rows()}
    kept, examined, rej_toi, rej_faint, rej_none, rej_no91 = [], 0, 0, 0, 0, 0
    token = None
    seen = set()
    def check(tic, key):
        if tic in toi:
            return "toi", None
        m = tessmag(key)
        if m is None:
            return "none", None
        if m > 10:
            return "faint", m
        return ("ok", m) if lc_key(tic, 91) else ("no91", m)

    if INDEX is not None:
        s90 = INDEX[90]
        examined = len(s90)
        both = [t for t in sorted(s90) if t in INDEX[91]]
        rej_no91 = examined - len(both)
        for tic in both:
            if tic in toi:
                rej_toi += 1
                continue
            m = tessmag(s90[tic])
            if m is None:
                rej_none += 1
            elif m > 10:
                rej_faint += 1
            else:
                kept.append((tic, m, s90[tic], INDEX[91][tic]))
                if len(kept) == 100:
                    break
        token = None
    pending = []
    pool = cf.ThreadPoolExecutor(32)
    done = INDEX is not None
    while not done:
        url = BUCKET + "?list-type=2&prefix=tess/public/tid/s0090/" + (("&continuation-token=" + urllib.parse.quote(token)) if token else "")
        x = get(url).decode()
        for key in re.findall(r"<Key>([^<]+)</Key>", x):
            if not key.endswith("-s_lc.fits") or "fast-lc" in key:
                continue
            tic = int(key.split("/")[-1].split("-")[2])
            if tic in seen:
                continue
            seen.add(tic)
            pending.append((tic, key))
        t = re.search(r"<NextContinuationToken>([^<]+)</NextContinuationToken>", x)
        last_page = not t
        token = t.group(1) if t else None
        while pending and (len(pending) >= 64 or last_page):
            batch, pending = pending[:64], pending[64:]
            for (tic, key), (what, m) in zip(batch, pool.map(lambda c: check(*c), batch)):
                examined += 1
                if what == "toi":
                    rej_toi += 1
                elif what == "none":
                    rej_none += 1
                elif what == "faint":
                    rej_faint += 1
                elif what == "no91":
                    rej_no91 += 1
                else:
                    kept.append((tic, m, key, v_key(tic)))
                if len(kept) == 100:
                    done = True
                    break
            print(f"field: examined {examined}, kept {len(kept)}", file=sys.stderr, flush=True)
            if done:
                break
        if last_page:
            break
    head = [f"# Unfiltered bright stars without a TOI, sectors 90 and 91, held-out for engine 0.6. Built {today()} by validation/scripts/v06_lists.py.",
            "# Candidates: TIC ids with a 2-minute light curve (*-s_lc.fits, no fast-lc) in sector 90, in key order of the paginated listing",
            "#   https://stpubdata.s3.amazonaws.com/?list-type=2&prefix=tess/public/tid/s0090/",
            f"# Rejected, in this order: tid in the NASA Exoplanet Archive toi table ({len(toi)} distinct tid); TESSMAG (primary header) missing or > 10;",
            "#   no 2-minute light curve in sector 91.",
            "# No filter on the engine's result. The list stops at 100 stars.",
            f"# Examined: {examined}. Rejected: in TOI table {rej_toi}, TESSMAG > 10 {rej_faint}, no TESSMAG {rej_none}, no sector 91 {rej_no91}. Kept: {len(kept)}.",
            "tic,sectors,tmag"]
    with open(os.path.join(out_dir, "field-s90-91.csv"), "w") as f:
        f.write("\n".join(head) + "\n")
        for tic, m, k90, k91 in kept:
            f.write(f"{tic},90 91,{m}\n")
    json.dump({str(t): {"90": a, "91": b} for t, m, a, b in kept}, open(os.path.join(data_dir, "field-keys.json"), "w"))
    print(f"field: {len(kept)} kept of {examined} examined")


def binaries(out_dir, data_dir):
    tsv = get(VIZIER).decode()
    lines = [l for l in tsv.splitlines() if l and not l.startswith("#")]
    hdr = lines[0].split("\t")
    rows = []
    for l in lines[3:]:
        c = [x.strip() for x in l.split("\t")]
        if len(c) >= len(hdr) and c[0].isdigit():
            rows.append(dict(zip(hdr, c)))
    total = len(rows)
    cnt = {}
    for r in rows:
        cnt[r["TIC"]] = cnt.get(r["TIC"], 0) + 1
    s1 = [r for r in rows if r["Per"] and 0.6 <= float(r["Per"]) <= 10]
    s2 = [r for r in s1 if cnt[r["TIC"]] == 1]
    used = used_tics()
    s3 = [r for r in s2 if int(r["TIC"]) not in used]
    s3.sort(key=lambda r: int(r["TIC"]))
    s4 = [r for r in s3 if int(r["TIC"]) > 14709809]
    kept, skipped = [], 0
    with cf.ThreadPoolExecutor(16) as pool:
        for r in s4:
            tic = int(r["TIC"])
            secs = sorted({int(x) for x in re.findall(r"\d+", r["Sectors"])})
            have = sectors_with_lc(tic, secs, pool)
            if has_consecutive(have):
                kept.append((r, have))
                if len(kept) == 50:
                    break
            else:
                skipped += 1
    head = [f"# Binaries C: held-out eclipsing binaries for engine 0.6 (continuation after binaries-b.csv). Built {today()} by validation/scripts/v06_lists.py.",
            "# Source: Prsa et al. 2022, VizieR J/ApJS/258/16/tess-ebs, from the CfA mirror:",
            f"#   {VIZIER}",
            f"#   -> {total} rows.",
            f"# 1. Period present and 0.6 <= Per <= 10 d -> {len(s1)}. 2. One ephemeris per star (TIC exactly once in the whole table) -> {len(s2)}.",
            f"# 3. Exclude every TIC in validation/targets/*.csv ({len(used)} distinct) -> {len(s3)}. 4. TIC above 14709809 (last of binaries-b), ascending -> {len(s4)}.",
            "# 5. For each, the catalogue sectors with a 2-minute light curve in the public bucket; kept if two are consecutive.",
            f"# Kept {len(kept)} (the first 50, or all if fewer); skipped without consecutive sectors: {skipped}.",
            "tic,sectors,period_days",]
    with open(os.path.join(out_dir, "binaries-c.csv"), "w") as f:
        f.write("\n".join(head) + "\n")
        for r, have in kept:
            f.write(f"{r['TIC']},{' '.join(map(str, sorted(have)))},{r['Per']}\n")
    json.dump({r["TIC"]: have for r, have in kept}, open(os.path.join(data_dir, "binaries-c-keys.json"), "w"))
    print(f"binaries C: {len(kept)} kept of {len(s4)} candidates")


def fetch(keys_file, data_dir):
    """Downloads every file named in a keys file written above."""
    keys = json.load(open(keys_file))
    jobs = [(int(t), k) for t, m in keys.items() for k in m.values()]
    with cf.ThreadPoolExecutor(12) as pool:
        list(pool.map(lambda j: download(j[1], data_dir, j[0]), jobs))
    print(f"{len(jobs)} files in {data_dir}")


if __name__ == "__main__":
    what, out_dir, data_dir = sys.argv[1], sys.argv[2], sys.argv[3]
    os.makedirs(data_dir, exist_ok=True)
    CACHE = os.path.join(data_dir, "cache")
    os.makedirs(CACHE, exist_ok=True)
    if what == "field":
        build_index(data_dir, [90, 91])
    elif what == "planets":
        build_index(data_dir, list(range(MAX_SECTOR, 0, -1)))
    if what == "fetch":
        fetch(out_dir, data_dir)
    else:
        {"planets": planets, "field": field, "binaries": binaries}[what](out_dir, data_dir)

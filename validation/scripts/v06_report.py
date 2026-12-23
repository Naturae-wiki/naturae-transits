#!/usr/bin/env python3
"""Counts the results of engine 0.6 against the criteria of
docs/superpowers/specs/2026-12-22-engine-0.6-consecutive-sectors-design.md.

    python3 v06_report.py quiet  FIELD_JSONL FIELD_CSV          > quiet-e.csv rows
    python3 v06_report.py verdict RUN_DIR TARGETS_DIR           > table

RUN_DIR holds planets.jsonl, field.jsonl, binaries.jsonl, inject.jsonl
written by `cargo run --example validate06`.
"""
import csv, json, os, statistics, sys

TOL = 0.01


def load(path):
    return [json.loads(l) for l in open(path) if l.strip()]


def rows(path):
    return list(csv.DictReader(l for l in open(path) if not l.startswith("#")))


def at(p, ref):
    return abs(p - ref) / ref <= TOL


def in_window(s, t):
    return (t - s["t0"] + s["duration"] / 2.0) % s["period"] < s["duration"]


def quiet(field_jsonl, field_csv):
    order = [int(r["tic"]) for r in rows(field_csv)]
    by = {r["tic"]: r for r in load(field_jsonl)}
    out = []
    for tic in order:
        r = by.get(tic)
        if not r or "error" in r:
            continue
        s = r["single05"]
        if len(s) == 2 and all(x["analysed"] and not x["signal"] and x["dips"] == 0
                               and not x["variable"] and x["noise_factor"] <= 2.0 for x in s):
            out.append(tic)
    return out


def verdict(run, targets):
    res = []

    def crit(name, measured, ok, threshold):
        res.append((name, measured, threshold, "PASS" if ok else "MISSED"))

    # Planets E
    pl = {int(r["tic"]): float(r["period_days"]) for r in rows(os.path.join(targets, "planets-e.csv"))}
    rep = {r["tic"]: r for r in load(os.path.join(run, "planets.jsonl"))}
    n = len(pl)
    rec = flagged = var = 0
    for tic, per in pl.items():
        r = rep[tic]
        if "error" in r:
            continue
        hits = [s for s in r["periodic"] if at(s["period"], per)]
        if hits:
            rec += 1
            if all(s["binary"] for s in hits):
                flagged += 1
        elif r["variables"]:
            var += 1
    crit("Planets E recovered at the catalogue period", f"{rec} of {n}", rec >= 0.85 * n, f"≥ 85 % ({0.85*n:g})")
    crit("Recovered planets E flagged as likely eclipsing binaries", f"{flagged} of {rec} ({100*flagged/max(rec,1):.1f} %)", flagged <= 0.10 * rec, "≤ 10 %")
    crit("Planets E labelled periodic variable instead of recovered", f"{var} of {n}", var <= 0.03 * n, f"≤ 3 % ({0.03*n:g})")

    # Field
    fr = [r for r in load(os.path.join(run, "field.jsonl")) if "error" not in r]
    nf = len(fr)
    withp = sum(1 for r in fr if r["periodic"])
    unfl = sum(1 for r in fr if any(not s["binary"] for s in r["periodic"]))
    analysed_sectors = sum(1 for r in fr for s in r["sectors"] if s["status"] == "Analysed")
    outside = sum(1 for r in fr for d in r["dips"] if not any(in_window(s, d["t0"]) for s in r["periodic"]))
    secs = statistics.median(r["secs"] for r in fr)
    crit("Unfiltered stars (s90+91) with a periodic signal", f"{withp} of {nf}", withp <= 0.15 * nf, f"≤ 15 per 100 ({0.15*nf:g})")
    crit("Periodic signals without a binary flag, unfiltered stars", f"{unfl} of {nf}", unfl <= 0.05 * nf, f"≤ 5 per 100 ({0.05*nf:g})")
    crit("Dips outside the transits of a periodic signal, unfiltered stars", f"{outside} in {analysed_sectors} star-sectors",
         outside <= 0.25 * analysed_sectors, f"≤ 25 per 100 star-sectors ({0.25*analysed_sectors:g})")

    # Injections
    inj = [r for r in load(os.path.join(run, "inject.jsonl")) if "error" not in r]
    per = [t for r in inj for t in r["trials"] if t["kind"] == "periodic"]
    grid = [t for t in per if t["depth_ppm"] != 300.0]
    pool = [t for t in grid if t["depth_ppm"] >= 1000 and t["period"] <= 7]
    a = sum(t["recovered"] for t in pool)
    crit("Periodic injections, depth ≥ 1000 ppm and P ≤ 7 d", f"{a} of {len(pool)} ({100*a/max(len(pool),1):.1f} %)", a >= 0.90 * len(pool), "≥ 90 %")
    recd = [t for t in grid if t["recovered"]]
    f = sum(t["flagged"] for t in recd)
    crit("Recovered injections flagged as likely binaries (0.5 grid)", f"{f} of {len(recd)} ({100*f/max(len(recd),1):.1f} %)", f <= 0.05 * len(recd), "≤ 5 %")
    sing = [t for r in inj for t in r["trials"] if t["kind"] == "single" and t["status"] == "analysed"]
    sp = [t for t in sing if t["depth_ppm"] >= 2000]
    b = sum(t["recovered"] for t in sp)
    crit("Single injected dips (second sector), depth ≥ 2000 ppm", f"{b} of {len(sp)} ({100*b/max(len(sp),1):.1f} %)", b >= 0.80 * len(sp), "≥ 80 %")
    c = sum(t["turned_periodic"] for t in sing)
    crit("Single injected dips that give a periodic signal", f"{c} of {len(sing)} ({100*c/max(len(sing),1):.1f} %)", c <= 0.05 * len(sing), "≤ 5 %")

    # Binaries C
    bi = {int(r["tic"]): float(r["period_days"]) for r in rows(os.path.join(targets, "binaries-c.csv"))}
    br = {r["tic"]: r for r in load(os.path.join(run, "binaries.jsonl"))}
    ident = 0
    for tic, P in bi.items():
        r = br[tic]
        if "error" in r:
            continue
        ok = lambda p: at(p, P) or at(p, P / 2)
        if any(s["binary"] and ok(s["period"]) for s in r["periodic"]) or any(ok(v["period"]) for v in r["variables"]):
            ident += 1
    crit("Eclipsing binaries C identified as non-planets at P or P/2", f"{ident} of {len(bi)}", ident >= 0.80 * len(bi), f"≥ 40 of 50 ({0.8*len(bi):g})")

    # New criteria
    for depth, thr in ((500.0, 0.80), (300.0, 0.30)):
        pts = [t for t in per if t["depth_ppm"] == depth and t["period"] in (7.0, 12.0)]
        k = sum(t["recovered"] for t in pts)
        crit(f"Periodic injections {depth:g} ppm at 7 and 12 d, quiet E, both sectors", f"{k} of {len(pts)} ({100*k/max(len(pts),1):.1f} %)",
             k >= thr * len(pts), f"≥ {thr*100:g} %")
    crit("Median time per field star, two sectors, this Mac (10 at a time)", f"{secs:.1f} s", secs <= 30.0, "≤ 30 s")

    print("| Criterion | Measured | Threshold | Verdict |\n|---|---|---|---|")
    for name, m, t, v in res:
        print(f"| {name} | {m} | {t} | {v} |")
    # Injection table
    print("\n| depth ppm | 1 d | 3 d | 7 d | 12 d |\n|---|---|---|---|---|")
    for d in (200.0, 300.0, 500.0, 1000.0, 2000.0, 5000.0):
        cells = []
        for p in (1.0, 3.0, 7.0, 12.0):
            pts = [t for t in per if t["depth_ppm"] == d and t["period"] == p]
            cells.append(f"{sum(t['recovered'] for t in pts)}/{len(pts)}" if pts else "–")
        print(f"| {d:g} | " + " | ".join(cells) + " |")


if __name__ == "__main__":
    if sys.argv[1] == "quiet":
        for t in quiet(sys.argv[2], sys.argv[3])[:20]:
            print(t)
    else:
        verdict(sys.argv[2], sys.argv[3])

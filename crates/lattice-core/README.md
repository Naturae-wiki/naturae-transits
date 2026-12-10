# lattice-core

Exact enumeration of fixed lattice animals by size `n` and site perimeter `t` — the
numbers `g(n, t)` behind the low-density series of site percolation — for the second
compute project proposed in
`docs/superpowers/specs/2026-12-10-second-compute-project-proposal.md`.

Version `lattice-core 0.1.0`. Pure library: no `unsafe`, no I/O, no threads, no floating
point, checked `u64` counters (overflow is an error, never a wrapped number), visit order
fixed by the algorithm alone.

## What it computes

- Lattices: `sq` (Z², fixed polyominoes, validation), `sc` (Z³, fixed polycubes, the
  target), `hc4` (Z⁴, validation).
- `g(n, t)`: number of fixed animals with `n` cells and `t` empty neighbour sites.
  `Σ_t g(n, t) = A(n)` (OEIS A001168, A001931, A151830).
- Algorithm: Redelmeier's, as specified in the proposal. Byte grid of side `2·n_max + 3`
  (count of animal neighbours, "in animal" and "forbidden" bits); origin = smallest cell in
  (z, y, x) order, the other half-space forbidden but counted in the perimeter; untried set
  kept as a stack (pop the top; neighbours pushed in the order −x, −y, −z, +x, +y, +z), with
  Dodds' second stack to restore it after a subtree; perimeter updated incrementally
  (`t' = t − [cnt(c) > 0] + free(c)`); the last **two** levels counted in bulk, with the
  perimeter (one level when `split = n_max − 1`). The full argument, including why every
  array index is in range, is in the doc comment of `src/engine.rs`.
- `series`: identity (7) of Luther & Mertens (`A(n+1)` from the polynomials up to `n`) and
  the mean-cluster-size coefficients `b(r)` (their equation (20), both forms), summed in
  the crate's own big integers (`bigint`, no dependency).
- `plan`: a deterministic task planner (ranges of equal estimated work); `campaign`: the
  verifier's coverage check and sum (one or two split levels).

## Tasks and results

A task (proposal format):

```json
{"engine":"lattice-core 0.1.0","params":{"lattice":"sc","n_max":20,"split":10},
 "input":{"first":4812331,"count":160,"max_nodes":"900000000000"}}
```

Count every animal of size `split..=n_max` descending from the prefixes (animals of size
`split`) number `first .. first+count−1`, 0-based in the engine's visit order. Limits:
`n_max ≤ 24`, `6 ≤ split ≤ 12`, `split ≤ n_max`, `1 ≤ count ≤ max_count(params)` (below),
`max_nodes` a canonical decimal string; unknown fields are refused. A range ending after
the last prefix is an error, not a short report.

**Report size.** No report can exceed 64 KiB (`MAX_REPORT_BYTES = 65,536`).
`task::worst_case_report_bytes(params, count)` is the exact length of the longest text
`Report::from_json` accepts for a task: status `complete`, every count, `first`,
`max_nodes`, `N_p`, `T_p` and `nodes` at 20 digits (`u64::MAX`), every row full from
`t = 0` to `max_perimeter(n)`:

```text
fixed 143 + len(ALGORITHM) 18 + len(params JSON) + 3·20 + 2·digits(count)
+ Σ_{n=split..n_max} (28 + digits(n) + 23·(max_perimeter(n)+1) − 1) + (n_max − split)
+ 48·count − 1
```

(a row is `{"n":…,"t_min":0,"counts":[…]}` with 22-byte entries and commas; a
`prefix_totals` entry is 47 bytes plus a comma). `max_count(params)` is the largest
`count` whose worst case fits; the test builds the maximal report and compares its length
byte for byte, at `max_count` and one above. `Report::from_json` refuses any text over the
limit before parsing, and checks the shape (rows, row widths, entry count, canonical `u64`
strings), so a report that parses is never longer than the computed worst case.

| params | `max_count` | worst case at `max_count` | worst case at count 1 |
| --- | --- | --- | --- |
| `sc` 15, split 8 | 1,167 | 65,534 B | 9,560 B |
| `sc` 16, split 8 | 1,134 | 65,521 B | 11,131 B |
| `sc` 18, split 10 | 1,099 | 65,500 B | 12,790 B |
| `sc` 20, split 10 | 1,020 | 65,494 B | 16,576 B |
| `sc` 20, split 12 | 1,065 | 65,524 B | 14,446 B |
| `hc4` 24, split 6 (smallest cap) | 501 | 65,518 B | 41,514 B |

(`limits <lattice> <n_max> <split>` prints these.) The proposal's `count ≤ 10^6` allowed
reports of about 30 MB; its example (count 160) is well inside the cap. Actual reports are
smaller than the worst case: the largest of the `n_max = 15` and `16` campaigns below
(about 1,000 prefixes) were 25–27 KB.

The result is canonical JSON (fixed field order, no whitespace, big integers as decimal
strings); its digest is the SHA-256 of the text:

```json
{"algorithm":"lattice-core 0.1.0","params":{...},"input":{...},"status":"complete",
 "prefixes_done":160,"g":[{"n":10,"t_min":24,"counts":["160","0","..."]},...],
 "prefix_totals":[["N_p","T_p"],...],"nodes":"812345678901"}
```

- `g`: one row per size `split..=n_max`, `counts[i] = g(n, t_min + i)`, trimmed of zeros at
  both ends. The `split` row is the prefixes themselves (its sum is `prefixes_done`).
- `prefix_totals`: per prefix, animals of size `n_max` in its subtree and the sum of their
  perimeters (for spot checks). `N_p = 0` is legitimate: some prefixes have no descendants.
- `nodes`: animals counted, `Σ g`.
- `status`: `complete`, or `budget_exceeded` if the task would count more than `max_nodes`
  animals. A stopped report covers exactly the first `prefixes_done` prefixes (whole
  subtrees, recomputed), so it is a shorter correct report, never a partial subtree.
- `Report::check_internal` checks everything a verifier can check without enumerating
  (echo of the task, row layout, `Σ g(split) = prefixes_done`, `Σ g = nodes`,
  `Σ N_p` and `Σ T_p` against the `n_max` row).

A campaign is summed by `campaign::sum_reports`: every report is checked (shape, internal
sums, status `complete`, one lattice and `n_max`), the ranges must tile the prefixes
exactly (`campaign::check_coverage`), and the rows below the largest split come from the
verifier's own enumeration. Summing all tasks of a split `k` gives the unsplit table
exactly (tested for several `(lattice, n_max, k)`), and so does a planned campaign with two
split levels (below).

## Planning tasks

`plan::Plan::build(lattice, n_max, k, n_probe, target, deep)` cuts the prefixes of size
`k`, in visit order, into consecutive ranges of roughly equal estimated work. The estimate
of a prefix is its `N_p` in a **probe** run at `n_probe < n_max` (animals of size `n_probe`
below it). A range closes before the prefix that would take it over `target`, or at
`max_count`; a prefix heavier than `target` is a task alone. The plan is canonical JSON
(parameters, then `[{"split","first","count","estimate"},…]`) with its own SHA-256, and is
a pure function of its parameters: building it twice, or from different machines, gives
the same bytes.

- **Probe from a finished campaign.** `N_p` is exactly what a report's `prefix_totals`
  holds, so the verified reports of a campaign at `(lattice, n_probe, k)` are a probe:
  `Plan::build_from_probe` / `plan-from-reports` give the same plan, bit for bit, as
  enumerating the probe (tested).
- **Heavy prefixes (`deep = 1, 2`).** A prefix over `target` is replaced by its
  descendants of size `k + deep`, which are one contiguous block of that numbering (the
  search finishes a subtree before the next; tested directly), cut the same way with their
  own probe estimates. Those are ordinary tasks with `split = k + deep`: **no new field in
  the task or the report**. What changes is the campaign: its tasks have two `split`
  values, so the coordinator's rule "params equal to the campaign" (proposal, change 5) has
  to accept `split ∈ {k, k + deep}` (or move `split` into `input`, or run the deep tasks as
  a sibling campaign). The verifier handles it: the uncovered prefixes of size `k` are the
  heavy ones, and the deep ranges must cover exactly their descendant blocks
  (`check_coverage`, which enumerates to size `k + deep` to find the blocks). Mixed
  campaigns sum to the unsplit table exactly (`tests/plan.rs`). At the targets recommended
  below no prefix is heavy, so `deep` is a safeguard, not part of the recommendation.
  `build_from_probe` supports `deep = 0` only.

## Running

```text
cargo test -p lattice-core                       # default suite, about 5 s once built
LATTICE_N_SC=14 LATTICE_N_SQ=20 LATTICE_N_HC4=12 \
  cargo test --release -p lattice-core --test reference -- --ignored --nocapture
cargo test --release -p lattice-core --test faults -- --ignored --nocapture   # V8, n_max 14

L="cargo run --release -p lattice-core --example lattice --"
$L enumerate sc 12 [--count-only]
$L task '<task json>'
$L plan sc 16 8 13 12000000 [deep] > plan.json    # plan; probe facts on stderr
$L plan-from-reports 20 <target> < probe_reports.jsonl > plan.json
$L plan-tasks < plan.json > tasks.jsonl
$L tasks sc 15 8 1000 > tasks.jsonl               # fixed count per task (for comparison)
$L sum < reports.jsonl          # verifier: coverage, totals, identity (7), b(r), table digest
$L truth < reports.jsonl > truth.txt              # true N_p per prefix
$L simulate truth.txt plan.json | fixed:COUNT     # true work per task of a plan
$L limits sc 20 10                                # report-size cap
$L bench sc 10 14 3 [--count-only] [--levels 1|2]
$L skew sc 13 10                # work per prefix subtree
$L prefixes sc 4                # the visit order
```

The campaign rehearsals below ran `plan` (or `tasks`), `plan-tasks`, then each task as its
own process (`task`, 4 at a time with `xargs -P`, CPU time from `/usr/bin/time`), then
`sum` over the reports.

The visit order is pinned: sizes ≤ 3 in full in `tests/engine.rs`, size 4 (19 `sq`, 86 `sc`
prefixes) by the SHA-256 of `prefixes <lattice> 4`.

## Validation (2026-12-10)

Reference numbers are in `tests/data`, each file with its source URL; all fetched on
2026-12-10 with curl (OEIS b-files; Luther–Mertens Table 5 extracted from the arXiv PDF
with `pdftotext`, not retyped). Every comparison is exact.

| Lattice | Reached | Exact comparisons, all equal |
| --- | --- | --- |
| `sc` | `n ≤ 14` unsplit (329 s wall, 173 s CPU) | A001931 `A(1..14)`; `A(15)` from identity (7); identity (7) for every `n ≤ 13`; `b3(0..14)` against A003211 and Luther–Mertens Table 5 (57 comparisons) |
| `sc` | `n ≤ 15` as a campaign: split 6 (117 tasks) and split 8 (109 tasks), summed by the `sum` verifier | `A(1..15)`, `A(16)` from (7), `b3(0..15)`: 47 of 47 for each split; the two summed tables are bit-identical (SHA-256 `e40e03a2…5759f`) |
| `sc` | `n ≤ 16` as a campaign (split 8) | `A(1..16)`, `A(17)` from (7), `b3(0..16)` against A003211 and Table 5: 50 of 50 (326 tasks, 8,768 CPU s, 2,070 s wall on 8 processes) |
| `sc` | `n ≤ 15` and `n ≤ 16` again as **planned** campaigns (split 8; 201 and 322 tasks), summed by the campaign verifier | the same comparisons, all equal; the `n ≤ 15` table is bit-identical to the two above (`e40e03a2…5759f`); `n ≤ 16` table SHA-256 `6c9bb4ba…2259e` |
| `sq` | `n ≤ 20` unsplit (315 s wall) | A001168 `A(1..20)`, `A(21)` from (7), identity (7) for `n ≤ 19`, the perimeter polynomials `g(n, t)` of A338210 for `n = 1..19` row by row, `b(0..20)` against A003203 (80 comparisons) |
| `hc4` | `n ≤ 12` unsplit (604 s wall) | A151830 `A(1..12)`, `A(13)` from (7), `b4(1..12)` against Luther–Mertens Table 5 (36 comparisons) |
| all | brute force | `g(n, t)` equal to a naive enumerator (growth + canonical translation) for every `n_max ≤ 10` (`sq`), `≤ 8` (`sc`), `≤ 6` (`hc4`) |

So V1 is met for `n ≤ 16` and V2 for `r ≤ 16`, V5 for every `n ≤ 16` (the last one gives `A(17)`), V6
for `n ≤ 15` with splits 6 and 8 (the proposal asks `n ≤ 16`). V8 is run (below). Not
reached on one machine: V1 to 19 and V2 to 18 need the C0 run (polynomials to 18, about
100–135 core-hours by the measurement below).

## Benchmark (2026-12-10)

Machine: Apple M6 (2 "Super" + 4 performance + 6 efficiency cores), 32 GB, macOS 27.2.1,
release build, one thread per run. The machine was shared with other jobs (load average
20–99 during the first runs, 10–55 during the later ones, at most 4 of these processes at
a time), so the numbers are **user CPU seconds** from `/usr/bin/time` (wall time was up
to 3× higher under load and is not meaningful here). "Animals" is `Σ_{m≤n} A(m)`,
everything the run counts. Even CPU time moves with the load: the same code gave 5.37–5.91
ns per animal per task in one campaign and 4.09–5.88 in the next (which cores the
scheduler used); compare numbers measured side by side.

One level in bulk (the first version):

| `sc`, `n_max` | animals | perimeter: CPU s (min–max of 5–6 runs) | ns per animal | count only: CPU s (3 runs) | ratio |
| --- | --- | --- | --- | --- | --- |
| 12 | 5.16·10⁸ | 2.64–3.03 | 5.1–5.9 | 0.78–0.82 | 3.2–3.9 |
| 13 | 3.84·10⁹ | 19.4–22.5 | 5.1–5.9 | 5.58–5.72 | 3.4–4.0 |
| 14 | 2.88·10¹⁰ | 151.6–172.7 | 5.3–6.0 | 37.4–40.3 | 3.8–4.6 |
| 15 (campaigns) | 2.17·10¹¹ | 1149, 1184, 1217 (sum over tasks) | 5.3–5.6 | | |
| 16 (campaigns) | 1.65·10¹² | 8768, 7510 (sum over tasks) | 4.5–5.3 | | |

(`n_max` 10 and 11 run in under a second and are noise-dominated.) The cost per animal does
not grow measurably from 12 to 16; the time grows by 7.3–7.8 per size, the growth of the
animal count (7.4–7.5).

**Two levels in bulk** (now the default; one and two levels side by side, same load):

| `sc`, `n_max` | perimeter, 1 level | perimeter, 2 levels | gain | count only, 1 level | 2 levels | gain |
| --- | --- | --- | --- | --- | --- | --- |
| 12 | 2.57, 2.65 | 1.85, 1.85 | 1.4 | | | |
| 13 | 19.91, 20.02, 20.06 | 15.33, 14.70, 14.50 | 1.31–1.38 | 4.67, 4.82 | 1.42, 1.90 | 2.5–3.4 |
| 14 | 143.1 | 103.9 (3.6 ns per animal) | 1.38 | | | |

Extrapolation with two levels (3.6–4.6 ns per animal: the side-by-side 3.6 and the
one-level range 5.3–6.0 divided by 1.31–1.38; drift 0–2 % per size): one run to
`n_max = 20` (it yields rows 19 and 20 together) is `5.80·10¹⁵` animals, **5,800–8,400
core-hours** of these cores; `n_max = 19` alone, 750–1,050; `n_max = 18` (C0), **100–135**.
Other hardware adds its own factor (±30 % between recent laptops is a fair guess; older
machines are slower). Two copies per task double it: 11,600–16,800 core-hours for C1, under
the V9 limit of 20,000.

The proposal's factor `F` (perimeter with bulk levels versus Dodds' three-level count only)
cannot be measured here without Dodds' program. With the proposal's figure for Thompson's
port (`n = 18` in 40 minutes on an 8-thread M1 Mac mini, 5.3 thread-hours) and the
100–135 core-hours above, `F ≈ 19–25` across machines (it was 27–33 with one level); on
equal hardware it is somewhat higher (an M6 core is faster than an M1 core).

## Task lengths and the planner (measured 2026-12-10)

Work per prefix is very uneven and the heaviest prefixes come first (prefix 0 is always the
heaviest). Fixed-count tasks inherit that; planned tasks do not. Real CPU seconds per task,
`sc`, split 8:

| campaign | tasks | min | median | 95th pct | max | max / median |
| --- | --- | --- | --- | --- | --- | --- |
| `n_max` 15, fixed 1,500 prefixes per task (first version) | 109 | 3.9 | 8.7 | | 40.7 | 4.7 |
| `n_max` 15, **planned** (probe 12, target 2.6·10⁶, 201 tasks) | 201 | 3.81 | 5.98 | 7.59 | 10.32 | 1.73 |
| `n_max` 16, fixed 500 prefixes per task (first version) | 326 | 8.8 | 21 | (90th: 48) | 173 | 8.2 |
| `n_max` 16, **planned** (probe 13, target 1.2·10⁷, 322 tasks) | 322 | 5.95 | 22.66 | 29.81 | 41.71 | 1.84 |

(These two planned runs weighted prefixes by subtree size; the planner now uses `N_p`,
which the table below evaluates. The smallest planned task is the last one, the leftover.)
CPU time follows the exact animal count of a task within the machine noise (4.1–5.9 ns per
animal per task), so the exact counts give a machine-independent comparison: with the true
`N_p` of every prefix from these campaigns (`truth`, `simulate`), the largest task's work
over the mean, for plans of the same number of tasks:

| probe `n_probe` (gap `n_max − n_probe`) | `n_max` 15, ~200 tasks: max / mean (95th / median) | `n_max` 16, ~325 tasks |
| --- | --- | --- |
| gap 1 (the reports of the `n_max − 1` campaign) | 1.20 (1.07) | 1.12 (1.06) |
| gap 2 | 1.44 (1.15) | 1.32 (1.15) |
| gap 3 | 1.73 (1.27) | 1.70 (1.25) |
| gap 4 | 2.12 (1.46) | 2.13 (1.40) |
| gap 5 | 2.60 (1.59) | 2.74 (1.63) |
| fixed count, same number of tasks | 5.02 (2.31) | 6.56 (2.80) |

The quality depends on the gap, hardly on the depth `n_max − k` (7 and 8 here). A probe at
gap `g` costs about `7.5^−g` of the campaign (gap 2: 1.8 %, gap 3: 0.24 %, gap 4: 0.03 %).

**Heaviest single prefix** (always prefix 0), as a share of all work: split 8: 1.3·10⁻⁴
(depth 3), 2.2·10⁻⁴ (4), 3.2·10⁻⁴ (5), 5.6·10⁻⁴ (7), 7.0·10⁻⁴ (8); split 10: 6.4·10⁻⁷ (1),
1.9·10⁻⁶ (2), 4.3·10⁻⁶ (3), 8.1·10⁻⁶ (4). The growth per level falls (split 8: ×1.64, 1.48,
1.33, 1.33, 1.24; split 10: ×3.0, 2.24, 1.87). At `n_max = 16` the heaviest prefix is 0.23
of a mean task of the 322, so no prefix needed the deep split. Continuing the falling
ratios, the heaviest split-10 prefix at depth 10 is 3.5–5·10⁻⁵ of the work (a factor 2 either
way would not surprise).

### Recommended plans

- **C0** (`sc`, `n_max = 18`): split **10**, probe `n_probe = 14` (gap 4; the probe costs
  about 100 CPU s), target `3.1·10⁶`: **9,199 tasks** (plan SHA-256 `896658d5…a236`; the
  report-size cap alone forces at least 7,548), mean 40–55 CPU s, the longest about 2.1×
  the mean (1.5–2 minutes), heaviest prefix 0.06 of the target. Split 10 rather than 8 so
  that C0's reports are the probe of C1.
- **C1** (`sc`, `n_max = 20`): split **10**, probe = **C0's verified reports** (`n_probe = 18`,
  gap 2, no extra cost; `plan-from-reports 20 <target>`), target about `A(18)/10⁴ ≈
  8.4·10⁹`: about **10,000–11,000 tasks** (the cap forces at least 8,133; a plan with the
  same target from a probe at 14 has 11,108), mean 0.55–0.8 core-hours, the longest about
  1.3–1.5× the mean (about one core-hour), 95th percentile about 1.15× the median. The
  heaviest prefix is then about 0.4–0.5 of a task: no deep split needed, but `plan` prints
  the heaviest prefix against the target, and `deep = 2` is there if tasks are made shorter.
  Without C0 at split 10, a probe at 16 (gap 4, about 2 core-hours) gives about 2.1× instead.

## Fault injection (V8, 2026-12-10)

`tests/faults.rs` takes a correct planned campaign and injects one fault at a time in one
report (or in the task list), then runs every verifier stage on the faulty campaign
(`envelope` = digest of the text and `Report::from_json`; `internal` = `check_internal`
against the assigned task; `spot` = how many of the task's prefixes, recomputed alone, show
a wrong `[N_p, T_p]`; `2nd copy` = an honest second copy's digest differs; `coverage`;
`totals` = `Σ_t g(n, t)` against A001931; `identity` = (7) for every `n ≤ n_max` against
A001931 and `b(r)` against A003211). Full run, `sc`, `n_max = 14`, split 8, 159 tasks, the
faulty task holds 1,197 prefixes (the default run, `n_max = 11`, finds the same uncaught
faults; a few verdicts depend on task sizes: there the forged echo of another task with a
different count also fails the envelope and internal checks):

| fault | envelope | internal | spot (prefixes) | 2nd copy digest | coverage | totals A(n) | identity (7), b(r) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| middle row: one count moved t -> t+1 | . | . | 0/1197 | X | . | . | X |
| middle row: whole row shifted by one t | . | . | 0/1197 | X | . | . | X |
| middle row: +1 (nodes unchanged) | . | X | 0/1197 | X | . | X | X |
| middle row: +1 and nodes +1 (consistent) | . | . | 0/1197 | X | . | X | X |
| middle row: change preserving moments 0..n_max+1-n | . | . | 0/1197 | X | . | . | . |
| row n_max-1: change preserving moments 0, 1, 2 | . | . | 0/1197 | X | . | . | . |
| top row: one count moved t -> t+1 | . | X | 0/1197 | X | . | . | X |
| top row: moved t -> t+1, one T_p +1 (consistent) | . | . | 1/1197 | X | . | . | X |
| top row: +1 | . | X | 0/1197 | X | . | X | X |
| top row: +1 with nodes, N_p, T_p adjusted (consistent) | . | . | 1/1197 | X | . | X | X |
| top row: +1, -2, +1 (count and mean kept) | . | . | 0/1197 | X | . | . | . |
| split row: one count moved t -> t+1 | . | . | 0/1197 | X | . | . | X |
| prefix dropped (subtree and its entry missing) | X | X | 1196/1197 | X | . | X | X |
| prefix dropped, report made consistent (N_p = T_p = 0) | . | . | 1/1197 | X | . | X | X |
| prefix duplicated (prefix 1 counted in place of prefix 2) | . | . | 1/1197 | X | . | X | X |
| prefix_totals: two entries swapped | . | . | 2/1197 | X | . | . | . |
| prefix_totals: one N_p moved to another prefix | . | . | 2/1197 | X | . | . | . |
| two tasks' reports swapped (echoes intact) | . | X | 1196/1197 | X | . | . | . |
| another task's report, echo forged to this task | . | . | 1196/1197 | X | . | X | X |
| report for another n_max | . | X | 1151/1197 | X | . | X | X |
| report for another split | . | X | 1197/1197 | X | X | X | X |
| report for another lattice | . | X | 1196/1197 | X | X | X | X |
| truncated (budget) report marked complete | X | X | 634/1197 | X | X | X | X |
| truncated, prefixes_done and entries padded | . | X | 604/1197 | X | . | X | X |
| honest budget_exceeded report kept as final | . | . | 0/0 | . | X | X | X |
| nodes total altered | . | X | 0/1197 | X | . | . | . |
| echo: max_nodes altered | . | X | 0/1197 | X | . | . | . |
| algorithm string altered | X | X | 0/1197 | X | . | . | . |
| digest altered (text honest) | X | . | 0/1197 | X | . | . | . |
| non-canonical JSON (one space) | X | . | 0/1197 | X | . | . | . |
| task list: overlapping ranges (honest reports) | . | . | 0/0 | . | X | X | X |
| task list: gap between ranges (honest reports) | . | . | 0/0 | . | X | X | X |
| task list: one task missing | . | . | 0/0 | . | X | X | X |
| task list: one task submitted twice | . | . | 0/1197 | . | X | X | X |

What **no single-copy check** catches (pinned in the test): the three table faults that keep
the moments the identities see, and the two `prefix_totals` faults that keep their sums:

- a change of row `n` that keeps its moments `Σ_t g(n,t) C(t, j)` for `j = 0..n_max + 1 − n`
  (for the top row: count and mean, e.g. `+1, −2, +1`; for row `n_max − 1`: also the
  second moment, e.g. `+1, −3, +3, −1`);
- per-prefix totals moved between prefixes (only their sums are checked; a spot check finds
  it with probability 2/count per sample).

Why: identity (7) for `A(n+1)`, and `b(r)`, use row `m` only through the moments
`j = n + 1 − m`; the totals are moment 0. So with one copy every fault that changes some
`A(n)` or some `b(r)` (`r ≤ n_max`) in one row is caught, but the polynomials themselves are
checked only up to those moments: the new top rows of C1, `g(19, t)` and `g(20, t)`, only in
count, mean and (row 19) variance. If the polynomials are to be published as results, one
copy plus global checks is not enough for them; two copies (or a second copy of every task
for the top rows) is. The spot check as specified (recompute one prefix, compare `N_p`,
`T_p`) cannot see a fault in the middle rows at all. This is input for the owner's decision
4 ("Quante copie"), not a decision.

## Not done yet

- V3 in 3D: Mertens' data page with the published `sc` perimeter polynomials could not be
  reached (DNS failure for `www-e.ovgu.de`, 404 at `www.ovgu.de/mertens/...`), and no other
  source of the 3D `g(n, t)` was found; the 3D distribution in `t` is validated through
  identity (7) and the `b3(r)` series (V2, V5), and through the brute-force enumerator for
  `n ≤ 8`.
- V4 used OEIS A151830 for `A4(n)` instead of evaluating the polynomials of Luther–Mertens
  Table 3 at `d = 4`.
- V7 (three platforms) is not run; there is one pinned report digest (`tests/task.rs`).
- Big integers: tested against `i128` (edge values, 200,000 random pairs), beyond 128 bits
  by residues modulo five primes and known expansions, and on synthetic tables (realistic
  `sc` magnitudes to `n = 22`, extreme ones with 47-digit sums) against an independent
  evaluation mod p. Not tested on real `g(n, t)` beyond `n = 16` (none exist here); for
  realistic tables the largest term to `n = 22` is about `10²²`, far inside `i128`, so the
  old `i128` path would not have overflowed either.
- No three-level bulk; the count-only path is this crate's search, not Dodds' program.
- The plan's estimates use one probe; prefixes that are heavy only beyond the probe depth
  are not split by `deep`. `plan-from-reports` supports `deep = 0` only.
- The coordinator changes for planned campaigns (two `split` values with `deep`, the count
  cap per parameters) are not made; this crate only checks them.
- `ALGORITHM` is still `lattice-core 0.1.0`: reports are byte-identical to the first
  version's, but tasks above the new count cap are now refused.

## Planned campaign check, `sc` (2026-12-10)

What was run: release build; the planner, then every task as its own process (6 at a
time, `/usr/bin/time`), then the `sum` verifier. `sc`, split 8, two levels in bulk. The
machine was shared (load average 5 at the start of the first run, 18 to 54 during the
second), so wall times of the second run are inflated; CPU seconds are the fairer number.

**`n_max = 16`.** Plan: probe at `n_probe = 13`, target 1.2·10⁷, plan SHA-256
`fd4a19b1…b0fd2`. Plan, run and sum took about 21 minutes of wall time.

| item | value |
| --- | --- |
| tasks | 279 |
| wall time per task, min / median / max | 1.77 s / 25.1 s / 38.8 s |
| CPU time per task, min / median / max | 1.46 s / 24.7 s / 36.8 s |
| total core-seconds (user + sys) | 6,920 (sum of wall times: 7,182) |
| largest report | 27,781 bytes (cap 65,536) |
| `A(1..16)` against OEIS A001931 | 16 of 16 equal |
| `A(17)` from identity (7) against A001931 | equal (10,977,812,452,428) |
| `b3(0..16)` against A003211 and Luther-Mertens Table 5 | 33 of 33 equal (the table has fewer terms than A003211) |
| table SHA-256 | `6c9bb4ba…2259e`, the same as the earlier planned `n ≤ 16` campaign |

No mismatch. The perimeter counts `g(n, t)` of `sc` have no reference data in `tests/data`
(see "Not done yet"), so they are checked only through identity (7) and `b3(r)`.

**`n_max = 17`.** Plan: probe at `n_probe = 16` (the reports above), target 5·10⁹, 291 tasks,
plan SHA-256 `5aad4efb…1402`. It was started at 03:40 and stopped at 04:39 with 90 tasks
done, because the machine was busy and the projection passed the time limit. It was resumed
at 04:52: each kept report was checked (complete, same task as in the plan, one JSON line),
and only the 201 missing tasks were run, 6 processes at a time. It finished at 06:44.

| item | value |
| --- | --- |
| tasks | 291 |
| wall per task, min / median / max | 41.7 s / 196 s / 411 s (machine shared, load average 6 to 65) |
| CPU per task, min / median / max | 41.7 s / 184 s / 222 s |
| total core-seconds (user + sys) | 53,689 (sum of wall times: 60,515) |
| largest report | 29,590 bytes (cap 65,536) |
| `A(1..17)` against OEIS A001931 | 17 of 17 equal (`A(17)` = 10,977,812,452,428) |
| `A(18)` from identity (7) against A001931 | equal (84,384,157,287,999) |
| `b3(0..17)` against A003211 and Luther-Mertens Table 5 | 35 of 35 equal |
| table SHA-256 | `ba60878a…ccef` |

No mismatch. `A(17)` is now counted directly, and agrees with the value the `n = 16`
campaign gave through identity (7). As before, the perimeter counts have no direct
reference data; they are checked through identity (7) and `b3(r)`. The `n = 17` run took
about 7.8 times the CPU of `n = 16`, as `A(17)/A(16)` predicts.

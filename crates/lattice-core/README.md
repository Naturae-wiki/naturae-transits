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
  (`t' = t − [cnt(c) > 0] + free(c)`); the last level counted in bulk. The full argument,
  including why every array index is in range, is in the doc comment of `src/engine.rs`.
- `series`: identity (7) of Luther & Mertens (`A(n+1)` from the polynomials up to `n`) and
  the mean-cluster-size coefficients `b(r)` (their equation (20), both forms), in checked
  `i128`.

## Tasks and results

A task (proposal format):

```json
{"engine":"lattice-core 0.1.0","params":{"lattice":"sc","n_max":20,"split":10},
 "input":{"first":4812331,"count":160,"max_nodes":"900000000000"}}
```

Count every animal of size `split..=n_max` descending from the prefixes (animals of size
`split`) number `first .. first+count−1`, 0-based in the engine's visit order. Limits:
`n_max ≤ 24`, `6 ≤ split ≤ 12`, `split ≤ n_max`, `1 ≤ count ≤ 10^6`, `max_nodes` a
canonical decimal string; unknown fields are refused. A range ending after the last prefix
is an error, not a short report.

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

Summing all tasks of a split `k`, plus the sizes below `k` from an unsplit run, gives the
unsplit table exactly (tested for several `(lattice, n_max, k)`).

## Running

```text
cargo test -p lattice-core                       # default suite, about 2 s
LATTICE_N_SC=14 LATTICE_N_SQ=20 LATTICE_N_HC4=12 \
  cargo test --release -p lattice-core --test reference -- --ignored --nocapture

cargo run --release -p lattice-core --example lattice -- enumerate sc 12 [--count-only]
cargo run --release -p lattice-core --example lattice -- task '<task json>'
cargo run --release -p lattice-core --example lattice -- tasks sc 15 8 1500 > tasks.jsonl
... -- sum < reports.jsonl          # verifier: totals, identity (7), b(r), table digest
... -- bench sc 10 14 3 [--count-only]
... -- skew sc 13 10                # work per prefix subtree
... -- prefixes sc 4                # the visit order
```

The campaign rehearsals below ran `tasks`, then each task as its own process (`task`,
8 at a time with `xargs -P`), then `sum` over the reports in task order.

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
| `sq` | `n ≤ 20` unsplit (315 s wall) | A001168 `A(1..20)`, `A(21)` from (7), identity (7) for `n ≤ 19`, the perimeter polynomials `g(n, t)` of A338210 for `n = 1..19` row by row, `b(0..20)` against A003203 (80 comparisons) |
| `hc4` | `n ≤ 12` unsplit (604 s wall) | A151830 `A(1..12)`, `A(13)` from (7), `b4(1..12)` against Luther–Mertens Table 5 (36 comparisons) |
| all | brute force | `g(n, t)` equal to a naive enumerator (growth + canonical translation) for every `n_max ≤ 10` (`sq`), `≤ 8` (`sc`), `≤ 6` (`hc4`) |

So V1 is met for `n ≤ 16` and V2 for `r ≤ 16`, V5 for every `n ≤ 16` (the last one gives `A(17)`), V6
for `n ≤ 15` with splits 6 and 8 (the proposal asks `n ≤ 16`). Not reached on one
machine: V1 to 19 and V2 to 18 need the C0 run (polynomials to 18, about 140–190 core-hours by the measurement below).

## Benchmark (2026-12-10)

Machine: Apple M6 (2 "Super" + 4 performance + 6 efficiency cores), 32 GB, macOS 27.2.1,
release build, one thread per run. The machine was shared with other jobs (load average
20–99 during the runs), so the numbers are **user CPU seconds** from `/usr/bin/time -l`
(wall time was up to 3× higher under load and is not meaningful here). "Animals" is
`Σ_{m≤n} A(m)`, everything the run counts.

| `sc`, `n_max` | animals | perimeter: CPU s (min–max of 5–6 runs) | ns per animal | count only: CPU s (3 runs) | ratio |
| --- | --- | --- | --- | --- | --- |
| 12 | 5.16·10⁸ | 2.64–3.03 | 5.1–5.9 | 0.78–0.82 | 3.2–3.9 |
| 13 | 3.84·10⁹ | 19.4–22.5 | 5.1–5.9 | 5.58–5.72 | 3.4–4.0 |
| 14 | 2.88·10¹⁰ | 151.6–172.7 | 5.3–6.0 | 37.4–40.3 | 3.8–4.6 |
| 15 (campaigns) | 2.17·10¹¹ | 1149, 1184 (sum over tasks) | 5.3–5.4 | | |
| 16 (campaign) | 1.65·10¹² | 8768 (sum over tasks) | 5.3 | | |

(`n_max` 10 and 11 run in under a second and are noise-dominated.) About 1.7–2.0·10⁸
animals per CPU-second with the perimeter: the cost per animal does not grow measurably
from 12 to 16, and the time grows by 7.3–7.8 per size, the growth of the animal count
(7.4–7.5).

Extrapolation (cost per animal 5.3–6.0 ns, drift 0–2 % per size, which covers what was
measured): one run to `n_max = 20` (it yields the rows 19 and 20 together) is
`5.80·10¹⁵` animals, **8,500–11,000 core-hours** of these cores; `n_max = 19` alone,
1,100–1,400; `n_max = 18` (C0), 140–180. Other hardware adds its own factor (±30 % is a
fair guess between recent laptops; older machines are slower). Two copies per task double
it. This is at the top of the proposal's 2,500–10,000 range and below the V9 limit of
20,000 for one copy, but not for two.

The proposal's factor `F` (perimeter with a one-level bulk versus Dodds' three-level count
only) cannot be measured here without Dodds' program. With the proposal's own figure for
Thompson's port (`n = 18` in 40 minutes on an 8-thread M1 Mac mini, 5.3 thread-hours) and
the 140–180 core-hours above, `F ≈ 27–33` across machines; on equal hardware it is likely
higher (an M6 core is faster than an M1 core). The count-only path of this crate (same
one-level search without the perimeter) is only 3.2–4.6× faster than the perimeter path,
so most of `F` comes from Dodds' last three levels, not from the perimeter arithmetic.

Work per prefix subtree (`skew sc <n_max> <k>`, nodes = animals of size `k..n_max` in the
subtree):

| `n_max` | `k` | prefixes | max / median per prefix | top 1 % of prefixes | tasks of 160 consecutive prefixes: max / median |
| --- | --- | --- | --- | --- | --- |
| 12 | 10 | 8,294,738 | 23 | 5.8 % of the work | 5.2 |
| 12 | 9 | 1,152,870 | 51 | 8.6 % | 7.1 |
| 12 | 8 | 162,913 | 79 | 10.9 % | 6.9 |
| 13 | 10 | 8,294,738 | 67 | 9.1 % | 9.5 |
| 13 | 9 | 1,152,870 | 116 | 11.8 % | 10.7 |
| 13 | 8 | 162,913 | 144 | 13.6 % | 9.0 |

The skew grows with the depth `n_max − k` (×1.5–2 per level here); the proposal's
campaign has depth 10, so per-prefix max/median of order 10³ and task max/median well
above 10 are to be expected. 0.5–0.7 % of the prefixes have no descendants at all. In the
`n_max = 15` campaigns, CPU time per task ranged 3.9–40.7 s (median 8.7) for split 8 with
1,500 prefixes per task, and 0.03–77.5 s (median 6.4) for split 6 with 30 per task; in
the `n_max = 16` campaign (split 8, 500 per task) 8.8–173 s, median 21, 90th percentile 48. The
heaviest tasks are mostly the first ones (the first prefixes start along +z), but heavy
tasks also appear further on (task 29 of 109, 73 of 109).

## Not done yet

- V3 in 3D: Mertens' data page with the published `sc` perimeter polynomials could not be
  reached (DNS failure for `www-e.ovgu.de`, 404 at `www.ovgu.de/mertens/...`), and no other
  source of the 3D `g(n, t)` was found; the 3D distribution in `t` is validated through
  identity (7) and the `b3(r)` series (V2, V5), and through the brute-force enumerator for
  `n ≤ 8`.
- V4 used OEIS A151830 for `A4(n)` instead of evaluating the polynomials of Luther–Mertens
  Table 3 at `d = 4`.
- V7 (three platforms) and V8 (20 injected faults) are not run; there is one pinned report
  digest (`tests/task.rs`) and a small tampering test.
- No two-level or three-level bulk counting; the count-only path is the same one-level
  search without the perimeter, not Dodds' program.
- A campaign verifier needs arbitrary-precision sums for `n = 20` (the `series` functions
  stop with an overflow error well before that would matter, never with a wrong number).
- Task lengths are uneven (see the benchmark); the coordinator will need the budget and
  re-splitting, or task ranges chosen by measured work.

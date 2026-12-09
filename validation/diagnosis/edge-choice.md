# Choice of edge_days (engine 0.3)

Data: /tmp/edge-choice/<value>/. Rule: design note 2026-12-09-engine-0.3, "Bordi dei segmenti".

| measure | edge_days = 0 | edge_days = 0.1 | edge_days = 0.25 | edge_days = 0.5 |
|---|---|---|---|---|
| planets A recovered | 91 / 100 | 90 / 100 | 90 / 100 | 89 / 100 |
| planets B recovered | 93 / 100 | 93 / 100 | 93 / 100 | 92 / 100 |
| planets A + B recovered (need >= 180) | 184 | 183 | 183 | 181 |
| recovered planets flagged as binaries (A, B) | 3, 3 | 3, 3 | 3, 3 | 3, 3 |
| periodic injections pooled, A | 180 / 180 | 180 / 180 | 180 / 180 | 180 / 180 |
| periodic injections pooled, B | 160 / 180 | 160 / 180 | 160 / 180 | 160 / 180 |
| pooled A + B (need >= 335) | 340 | 340 | 340 | 340 |
| injected recovered and flagged as binaries (A, B) | 0 / 321, 0 / 238 | 0 / 321, 0 / 236 | 0 / 321, 0 / 235 | 0 / 321, 0 / 234 |
| single dips recovered >= 2000 ppm (A, B) | 40 / 40, 33 / 40 | 40 / 40, 33 / 40 | 40 / 40, 33 / 40 | 40 / 40, 33 / 40 |
| single dips turned periodic (A, B) | 0 / 60, 2 / 60 | 0 / 60, 0 / 60 | 0 / 60, 0 / 60 | 0 / 60, 0 / 60 |
| s14: stars with a periodic signal | 17 | 16 | 15 | 11 |
| s14: periodic signals without a binary flag | 10 | 9 | 8 | 4 |
| s14: dips | 66 | 56 | 40 | 39 |
| s14: dips not matching a periodic signal | 43 | 36 | 19 | 20 |
| s14: periodic signals by label | eclipsing_binary 7, spurious 7, variable 3 | eclipsing_binary 7, new 2, spurious 4, variable 3 | eclipsing_binary 7, new 1, spurious 4, variable 3 | eclipsing_binary 7, spurious 1, variable 3 |
| s14: dips by label | instrumental 33, part_of_eclipse 29, stellar_variability 3, unclear 1 | instrumental 3, new 22, part_of_eclipse 27, stellar_variability 3, unclear 1 | new 10, part_of_eclipse 26, stellar_variability 3, unclear 1 | new 11, part_of_eclipse 26, stellar_variability 2 |
| s14: non-real periodic + non-real dips | 10 + 37 | 9 + 29 | 8 + 14 | 4 + 13 |
| **s14: non-real signals (rule)** | **47** | **38** | **22** | **17** |
| TIC 12029932 flagged (flags, P, depth, deepest event) | (True, ['TooDeep'], 5.277, 0.0489, 0.0671) | (True, ['TooDeep'], 5.277, 0.0489, 0.0671) | (True, ['TooDeep'], 5.277, 0.0489, 0.0671) | (True, ['TooDeep'], 5.277, 0.0489, 0.0671) |

## Periodic injections B, recovered / trials

edge_days = 0

| depth ppm | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 | 6 / 20 | 0 / 20 | 0 / 20 | 0 / 20 |
| 500 | 16 / 20 | 8 / 20 | 5 / 20 | 5 / 20 |
| 1000 | 18 / 20 | 17 / 20 | 17 / 20 | 10 / 20 |
| 2000 | 18 / 20 | 18 / 20 | 18 / 20 | 15 / 20 |
| 5000 | 18 / 20 | 18 / 20 | 18 / 20 | 13 / 20 |

edge_days = 0.1

| depth ppm | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 | 6 / 20 | 0 / 20 | 0 / 20 | 0 / 20 |
| 500 | 16 / 20 | 8 / 20 | 5 / 20 | 5 / 20 |
| 1000 | 18 / 20 | 17 / 20 | 17 / 20 | 10 / 20 |
| 2000 | 18 / 20 | 18 / 20 | 18 / 20 | 13 / 20 |
| 5000 | 18 / 20 | 18 / 20 | 18 / 20 | 13 / 20 |

edge_days = 0.25

| depth ppm | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 | 6 / 20 | 0 / 20 | 0 / 20 | 0 / 20 |
| 500 | 16 / 20 | 8 / 20 | 5 / 20 | 5 / 20 |
| 1000 | 18 / 20 | 17 / 20 | 17 / 20 | 10 / 20 |
| 2000 | 18 / 20 | 18 / 20 | 18 / 20 | 12 / 20 |
| 5000 | 18 / 20 | 18 / 20 | 18 / 20 | 13 / 20 |

edge_days = 0.5

| depth ppm | 1 d | 3 d | 7 d | 12 d |
|---|---|---|---|---|
| 200 | 6 / 20 | 0 / 20 | 0 / 20 | 0 / 20 |
| 500 | 16 / 20 | 8 / 20 | 5 / 20 | 5 / 20 |
| 1000 | 18 / 20 | 17 / 20 | 17 / 20 | 10 / 20 |
| 2000 | 18 / 20 | 18 / 20 | 18 / 20 | 11 / 20 |
| 5000 | 18 / 20 | 18 / 20 | 18 / 20 | 13 / 20 |

## Rule

- edge_days = 0: planets A + B 184 (ok), pooled injections 340 vs 340 at 0 (ok): kept; non-real on s14: 47
- edge_days = 0.1: planets A + B 183 (ok), pooled injections 340 vs 340 at 0 (ok): kept; non-real on s14: 38
- edge_days = 0.25: planets A + B 183 (ok), pooled injections 340 vs 340 at 0 (ok): kept; non-real on s14: 22
- edge_days = 0.5: planets A + B 181 (ok), pooled injections 340 vs 340 at 0 (ok): kept; non-real on s14: 17

Chosen: edge_days = 0.5 (fewest non-real signals among the kept values; ties to the smaller value).

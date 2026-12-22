# Prototype: one search over several sectors of a star

Measured on 2026-12-22, following `docs/superpowers/specs/2026-12-22-joint-sectors-prototype-design.md`. That note was committed before any measurement (commit a162c1a). **Everything here is on already-used data**: the 49 stars that have two sectors downloaded among the validation's sets. None of it is evidence about new stars.

## Outcome

**The prototype misses all three points of the note's rule, so no engine version comes out of it.** It does find faint transits that one sector misses. But it costs more unflagged false alarms here, and about 40 times the computing time.

| Rule (fixed before measuring) | Measured | Met |
|---|---|---|
| 500 ppm at 7 and 12 d: at least 25 percentage points above one sector | 59 % → 80 % (+21 points) | no |
| Unflagged signals not above the two sectors alone | 2 joint, against 1 in the two sectors alone | no |
| Under 120 s per star on this Mac | median 205 s, max 289 s (10 stars at once, 12 cores) | no |

## Injections

22 stars are quiet in both sectors (nothing reported by 0.5 in either, noise factor ≤ 2 in both). The same transit is injected into both sectors: trapezoid, duration 0.1·P^(1/3) d, seed 1. "One sector" is the later sector searched alone by 0.5.

| Depth, period | One sector | Joint |
|---|---|---|
| 300 ppm, 7 d | 6 / 22 | 12 / 22 |
| 300 ppm, 12 d | 2 / 22 | 8 / 22 |
| 500 ppm, 7 d | 16 / 22 | 20 / 22 |
| 500 ppm, 12 d | 10 / 22 | 15 / 22 |

## False alarms (the 49 stars, no injection)

| | Periodic signals | Unflagged |
|---|---|---|
| 0.5, each sector alone (98 star-sectors) | 5 | 1 |
| Joint (49 stars) | 8 | 2 |

- **Unflagged joint signals:** TIC 7679229 and 7720786, both near 14 d, close to the search's 15-day cap. Both are flagged only `NearGaps`. They look like aliases across the two-year gap; not checked by eye.
- **Binaries:** the joint search also flags four binaries as binaries that neither sector alone reported (10224317, 24706359, 25117273, 25132314, all `SecondaryEclipse`). That is a gain, not a cost.
- **A lost signal:** the one unflagged one-sector signal (24694579, 9.4 d in sector 27) is not found jointly.

## Why it is slow, and what could change that

These sectors are two years apart (14 with 40, 1 with 27). A coherent search, where the phase must carry over the gap, needs a period grid about 15 times finer than one sector's: 510,000 trial periods up to 15 days. Sectors next to each other would cost much less, because the baseline is short. Neighbouring sectors are common for stars near the ecliptic poles.

Possible next steps, each needing a design note and a held-out test of its own:

- **Consecutive sectors only.** Same code; the grid stays close to one sector's.
- **An incoherent combination for distant sectors.** Add each period's score from each sector without carrying the phase: cheap, at the cost of some sensitivity.
- **A 14-day alias check.** The two unflagged signals are near 14 d, close to TESS's orbit length.

## What the code is

- `crates/transit-core/src/joint.rs`: puts the cleaned sectors in one curve and runs the 0.5 search, threshold, two-event check and binary checks on it, with its own period grid. It is not used by `analyze`. The engine's reports and `ALGORITHM` are unchanged.
- `bls::search_both_grid`: the same search over a given grid. `search_both` is unchanged in behaviour.
- `crates/transit-core/examples/joint_proto.rs`: the measuring program. Run it with `cargo run --release -p transit-core --example joint_proto -- DATA_DIR 10 > results.jsonl`, then `python3 summ.py results.jsonl`.

`results.jsonl` has one line per star.

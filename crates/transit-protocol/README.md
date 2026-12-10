# transit-protocol

Wire types and result checks of the Naturae volunteer-computing protocol,
shared by the `naturae-transits` client and the site.

- No I/O, no async, no `unsafe`; it does not depend on the engine.
- A result carries the engine's `Report::canonical_json()` as an opaque
  string and its SHA-256; only the envelope (`algorithm`, `params`, `tic`,
  `sectors[]`, and the sector of each `periodic` and `dips` entry) is read.
- Wire types ignore unknown fields; unknown error codes read as `unknown`.
- `Task::validate`, `CampaignFile::validate`, `check_submission` and
  `valid_light_curve_key` are the rules both sides apply.

The site vendors a copy, tests included: run
`tools/sync-protocol.sh <site-checkout>` from the transits repository.
Golden files in `tests/golden/` pin the wire format
(`BLESS_GOLDEN=1 cargo test -p transit-protocol` rewrites them); the engine
reports in `tests/reports/` are copies of the engine's fixtures.

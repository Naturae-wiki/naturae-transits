# Notes on `work.rs`: a claim whose answer is lost

**Status:** done. Both parts below are in the protocol crate, the site
(migration `0013_compute_claim_key.sql`) and this program. What the program
does differs from the plan in one point: it asks for `me.live` only when the
previous run stopped around a claim (a `claim.json` was left), not at every
start. At every start it would also give back the stars of a second `work`
run with the same connection and another `--state-dir`, and a lost work
folder without a `claim.json` is rare. The text below is the plan as it was
written.

## The gap

A claim is one request: the site picks a star, inserts an assignment
(`compute_assignments`, deadline = now + the campaign's `deadline_hours`,
48 by default) and answers with it. If the program dies, or the connection
breaks, after the site committed and before the program has written the
assignment to `state.json`, the star is reserved for this computer until its
deadline, and the program no longer knows it holds it. It also takes one of
the computer's live slots (`LIVE_PER_DEVICE` = 4) and of the account's
(`LIVE_PER_ACCOUNT` = 16) until then.

What the client does on its own (this branch):

- `claim.json` is written and flushed (`fsync`, then the directory) before
  the claim is sent. It holds the time and the ids of the assignments held
  at that moment.
- After the answer, the first thing done is to add the assignment to
  `state.json` (written whole to a temporary file, flushed, renamed, the
  directory flushed); only then is anything printed, downloaded or sent.
  Then `claim.json` is removed. It is removed after any answer, including
  "no star", an error, and a task refused and given back.
- At start, a `claim.json` with no entry in `state.json` that was not
  already held when it was written means the program stopped around a
  claim. The volunteer is told, in plain words, that a star may stay
  reserved for this computer until its deadline and that nothing needs
  doing. The record is then removed.

What it cannot do: find out *which* assignment it was, or whether there was
one. `GET /api/v1/compute/me` gives counts, not assignments, and a second
claim gets a new star. A broken connection after the site committed (the
answer lost on the way, no crash) is the same gap and is not even reported:
the program cannot tell a request that never arrived from an answer that
never came back.

## The change that closes it (site and protocol crate)

Two parts. The first closes the gap; the second lets the program clean up
what is already lost and lets `status` show the truth. Both are new optional
fields, so by the compatibility rules of the plan ("New optional field in
any message: protocol version unchanged") neither needs
`PROTOCOL_VERSION + 1`: an old site ignores them, an old program never sends
or reads them. The client keeps `claim.json` for old sites.

### 1. An idempotency key on the claim

Protocol crate (`wire.rs`):

```rust
pub struct ClaimRequest {
    pub client: ClientInfo,
    /// Chosen by the program, written to disk before the request is sent.
    /// The same key from the same computer gets the same assignment back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub claim_key: Option<Uuid>,
}
```

Wire:

```http
POST /api/v1/compute/tasks/claim
{"client":{…},"claim_key":"6f1c2a4e-…"}

200 {"task":{"id":"5a1e…", …,"deadline":"2026-12-12T10:00:00Z"},"retry_after":null}
```

Repeating the request with the same key:

| What the site holds for (this device, this key) | Answer |
| --- | --- |
| nothing | a normal claim; the new assignment stores the key |
| an assignment that is live (not submitted, not released, deadline ahead) | `200` with the **same** task: same `id`, same `deadline`, nothing inserted, live counts unchanged |
| an assignment that is no longer live | `200 {"task":null,"retry_after":<the usual>}` |

The key is per device: the same key from another computer of the same
account is a new claim (no assignment of one computer is handed to
another). A key is a UUID v4 the program draws; nothing else is derived
from it.

Site:

```sql
alter table compute_assignments add column claim_key uuid null;
create unique index compute_assignments_claim_key_idx
    on compute_assignments (device_id, claim_key) where claim_key is not null;
```

In `Store::claim` (`src/compute/work_db.rs`), inside the transaction and
after the account's computers are locked (so two requests with one key
cannot both insert): if `claim_key` is given, `select … from
compute_assignments where device_id = $1 and claim_key = $2`; if found,
answer as in the table, before the live counts are checked; otherwise go on
and insert with the key. The key goes away with the row (the existing
cleanup); nothing else keeps it. It is not personal data.

Program: `claim.json` gains `"key": "<uuid>"`, written before the claim.
At start, a record whose claim is not in `state.json` is claimed again with
the same key: a live assignment comes back and is kept (the work goes on,
nothing is lost) or, if the program no longer wants it, released with
reason `stopped`; `task: null` means there was none or it is over, and the
record is removed. The site gives that answer with its ordinary idle wait
(10 to 20 minutes), so the program does not wait on it: it sends one new
claim with a new key right away (after the usual gap between claims), and
waits or ends (`--no-wait`) only on the answer to that one. A claim that failed on the network is repeated with the
same key at the next turn instead of a fresh one, which closes the lost
answer case too.

### 2. `me` lists this computer's live assignments

```rust
pub struct MeResponse {
    // … the fields of today …
    /// This computer's assignments that are neither submitted nor released
    /// and whose deadline is ahead (at most LIVE_PER_DEVICE).
    #[serde(default)]
    pub live: Vec<LiveAssignment>,
}

pub struct LiveAssignment {
    pub id: Uuid,
    pub tic: u64,
    pub campaign: String,
    pub deadline: OffsetDateTime, // RFC 3339
}
```

```http
GET /api/v1/compute/me
200 {"device":{…},"account":{…},"stars_analysed":12,…,
     "live":[{"id":"5a1e…","tic":261136679,"campaign":"known-planets-test-1",
              "deadline":"2026-12-12T10:00:00Z"}]}
```

Site: one more query in the `me` handler (`src/compute/work.rs`):
`select a.id, t.tic, c.name, a.deadline from compute_assignments a join
compute_tasks t … join compute_campaigns c … where a.device_id = $1 and
a.submitted_at is null and a.released_at is null and a.deadline > now()
order by a.claimed_at`. Only the calling computer's own rows: nothing about
other computers or accounts.

Program: at start, with a `claim.json` left that has no key (written by
an older version), ask `me`; every live id that `state.json` does not hold
is released (`POST …/release`, reason `stopped`), so the star goes to
someone else at once instead of in two days. A record with a key does not
ask `me`: the keyed claim brings the star back, and the list also holds
the stars of another `work` run with the same token and another
`--state-dir`, which must not be given back. `status` can say "held by this computer: N" from the same list. The
part works for crashes that happened before part 1 shipped, and for any
other way the state was lost (a deleted folder, a restored backup).

Tests to add with the change: the protocol crate's round trip of both
optional fields and of old messages without them; on the site, the same
key twice gives one row and the same task, a key after submit or release
gives `task: null`, the same key from another device is a new claim, and
`me.live` holds only the caller's live rows; in the end-to-end harness, a
program killed between the claim's commit and its state write (a relay
that drops the answer) gets the same assignment back at the next start.

# Adding a search

The volunteer programs (the desktop app and the command line) do one search: dips in the light of stars, in the light curves of TESS. This page lists what changes when a second one is added, in the order to do it. Nothing here is built yet beyond the list with one entry.

## How a search is told apart

By the engine a task names. `transit-core 0.5.0` is version 0.5.0 of the engine family `transit-core`, and `naturae_client::searches::ALL` says which search each engine belongs to. A task for an engine that no search here has is refused, and the program says that it needs an update: that is how an older program meets a newer search. The site derives the kind of a campaign from the same name, so the protocol needs no new field for it.

## 1. The engine

A crate of its own beside `transit-core`, with the same promises (`docs/engine.md`): the same input gives the same bytes on every system, and the report is one canonical JSON text. Two volunteers are compared byte for byte. Its name is a new family, never `transit-core` with another version.

## 2. The search in `naturae-client`

- `src/searches.rs`: write its `Search` (a fixed `id`, the engine, what it needs, its parameters, the function that runs it) and add it to `ALL`. The tests there refuse two searches with one id or one engine family.
- What it needs from the network is an `Input`. If the light curves of TESS are not what it reads, add a variant: the compiler then points at `Worker::download` in `src/work.rs`, where each kind is fetched. A new source of data has its own limits on size and time, as `src/fetch.rs` has for TESS.
- `Task` names a star (`tic`) and its `sectors`, and `check_task` holds both to what TESS has. A search of something else needs new optional fields in `transit-protocol`.

## 3. The protocol

`crates/transit-protocol` is copied into the site (`tools/sync-protocol.sh`), so a change there is made in both places. Keep it additive: new optional fields, and `PROTOCOL_VERSION` stays 1.

One thing must change with the second engine: `ClientInfo` carries a single engine, and the site gives work by it. `client_info` in `src/api.rs` sends the engine of TESS. The program will have to say every engine it has (an optional list beside the field there is), and the site to give out tasks for any of them. Until then the site would never offer the second search to anybody.

## 4. The app

- `src/searches.rs` and `text::searches`: its name and one sentence. A test fails for a search without words. It then appears under *This computer* → Searches.
- That list says "on" beside the one search. With two, it needs a choice, kept in `settings.rs`, and the loop must ask the site only for the searches chosen (the same list of engines as in step 3).
- A finished report is read through `searches::tess_report`, which gives nothing for a report of another search. So a new search shows its star or object as done and draws nothing until it has a drawing of its own: in `model.rs` and `history.rs` where the report is read, in `screens/now.rs`, `simple.rs`, `stars.rs` and `signals.rs` where it is shown.
- The history already says which search a line is of (`Record::search`; a line without it is of TESS).
- Words such as "star", "dip" and "sector" in `text.rs` are those of TESS.

## 5. The site

Outside this repository: the kind of campaign, its tasks, how two reports are compared, and what the verifier checks. The verifier is this same program with a verifier token, so it can only check stars with the engines it has.

## Check

Run the gates in `docs/desktop-app.md`, then `tools/e2e/run.sh` against a site that has a campaign of each kind.

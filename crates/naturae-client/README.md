# naturae-client

The volunteer client of naturae.wiki as a library: connecting a computer
(`link`), keeping its token (`token`), talking to the coordinator (`api`),
fetching light curves from the TESS bucket (`fetch`, `mast`) and the work
loop (`work`). The command line `naturae-transits` uses it; the desktop app
will too.

The work loop prints nothing itself: it tells an observer what it does, as
typed events (`events::Event`), and ends with a typed error
(`events::LoopError`). The command line's observer prints each event's
`line()`, which is the line the program has always printed; the end-to-end
scenarios grep these lines, and `events::tests::lines_are_unchanged` holds
every one of them. `record` writes events down, one JSON line each, with the light-curve bytes
replaced by their SHA-256, and reads them back: the end-to-end harness
records a real run so the desktop app can be tested on it. A front end names itself to the site with
`api::set_client_name` (the default is `naturae-transits`).

Features:

- `keychain` (default): keep the token in the OS keychain. Without it only
  token files work.
- `e2e`: the end-to-end build. It uses its own keychain service
  (`wiki.naturae.compute.e2e`) and may talk to a local test server and
  bucket. A crate that uses this library must pass its own `e2e` feature on
  to it; `token::service_name()` and `token::E2E` let it check that.
- `local-bucket`: `fetch::Bucket::local` alone, for the unit tests of other
  crates. Use it only as a dev-dependency feature.
- `local-server`: a coordinator on `http://127.0.0.1:<port>/` alone, for
  the tests of other crates that link against an HTTP stub; a
  dev-dependency feature, never in a build volunteers get.

The unit tests never touch the OS keychain: they use `token::fake::MemoryStore`,
and under `cfg(test)` any use of `token::Keychain` panics.

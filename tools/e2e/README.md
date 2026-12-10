# End-to-end run

The real `naturae-transits` program, as a child process, against the real
site server (the other repository), a throwaway Postgres database and a fake
bucket. Everything stays on this machine: nothing is asked of naturae.wiki,
of GitHub, of arXiv or of the real bucket, and the OS keychain is never
touched.

```sh
tools/e2e/run.sh <site-checkout>                 # every scenario
tools/e2e/run.sh <site-checkout> e2e_link e2e_unlink   # only some
```

`<site-checkout>` is a checkout of the site with volunteer computing
(`src/compute`, `migrations`). `E2E_SITE=<site-checkout>` works too.

The script

1. builds the site (`cargo build --locked` there);
2. builds this program twice: plain, as volunteers get it, and with the
   `e2e` feature (the only build that has `--server` and `--bucket`);
3. creates a database `naturae_e2e_<random>` on the local Postgres server;
4. runs the ignored tests of `crates/naturae-transits/tests/e2e.rs`, one at
   a time, in release mode (the engine is slow otherwise);
5. drops the database, stops every process it started and removes its
   temporary folder, also when a scenario fails or the run is interrupted.

It exits non-zero when a build or a scenario fails. It can be run again at
once: nothing is left behind. After the builds, a run takes a few minutes.

## What it needs

- `cargo` and `psql`;
- a Postgres server on this machine where the current OS user may create and
  drop databases. Another server or user: `E2E_ADMIN_URL`
  (default `postgres://localhost/postgres`). Only the run's own database is
  ever touched; no role is made, no setting changed.

| Variable        | Meaning                                                        |
|-----------------|----------------------------------------------------------------|
| `E2E_SITE`      | the site checkout, when it is not the first argument           |
| `E2E_ADMIN_URL` | where the run's database is created and dropped                |
| `E2E_DATA_DIR`  | optional folder of real light curves, `<dir>/<tic>/*.fits`: the first scenario adds the stars it finds there (TIC 183985250 and 184240683 sector 2, TIC 186812530 sector 7) |
| `E2E_KEEP=1`    | keep the temporary folder (site logs, state folders) and print its path |

## How it is put together

Each scenario gets a site of its own: the site's binary with its dev
settings (`NATURAE_CONTENT_REPO=""`, `NATURAE_ARXIV_URL=""`), compute on, a
random `NATURAE_TOKEN_KEY`, one account on the verifier list, and a free
port. The program reaches it through a small relay on `127.0.0.1`, which a
scenario can close and open again (a site that is out of reach, a deploy)
or tell to lose the answers to claims,
and reads its light curves from a fake bucket on `127.0.0.1`.

The stars: the π Mensae light curve of the engine's own test data (it has a
transit), and quiet stars made on the spot (flat noise in a minimal FITS
file), which the engine finds nothing in. With `E2E_DATA_DIR`, a few real
light curves of known planets as well.

Shortcuts, all on the site's side of the database and all by SQL:

- accounts are inserted (signing in needs an OAuth provider);
- most linked computers are inserted with the hash of a random token (the
  token goes into a `--token-file`); one scenario links with the real
  device-code flow instead;
- a link is approved by setting its account, as the site's own tests do
  (approving on `/link` needs a signed-in browser); the site checks the
  rights again when the program asks for its token;
- one reader session is inserted, to remove a computer the way the account
  page does;
- what the site stored is read back.

Everything else is HTTP between the real program and the real site. The
volunteers that break the rules are played by a small client inside the
tests, made of the protocol crate and plain HTTP requests.

## The scenarios

| Test | What it shows |
|------|---------------|
| `e2e_campaign_two_volunteers_and_verifier` | `campaign build` and `upload`; two volunteers on two accounts work the campaign at once; equal digests; stars without signals are done, stars with signals wait for the verifier and are finished by `work --verifier`; candidates exist only after that; `me`, `status` and the database agree; the public counts show nothing of the (experimental) campaign; `campaign close` |
| `e2e_same_account_never_two_copies` | two computers of one account never hold or send two copies of one star |
| `e2e_killed_volunteer_resumes` | SIGKILL after the claim, after the download and after the analysis: the next start goes on from what was saved, downloads nothing twice and sends the saved result without computing it again |
| `e2e_forged_result_is_outvoted` | an invented signal in a report that passes every check: a third copy is asked for and the forger is outvoted; also the refusals on the way (wrong digest, stray signal, another computer's assignment, a second different result) |
| `e2e_three_different_results_are_disputed` | three copies, no two alike: the task waits for a person, only a verifier sees the list |
| `e2e_compute_switched_off_mid_run` | the site restarted without `NATURAE_COMPUTE` between a claim and its result. With `--once` (and `--no-wait`): the result is kept, the program says computing is off and ends without an error. Without a limit: it says computing is paused, stays alive touching nothing, and goes on by itself, sending the result, once computing is back (the harness passes the hidden `--pause-seconds 1`, so it asks every second or two instead of every few minutes). Also `status` and `unlink --local` with `--state-dir` naming the results still waiting, and `--once --no-wait` ending at once when there is no star |
| `e2e_site_restart_between_claim_and_result` | a deploy between a claim and its result loses nothing |
| `e2e_deadline_passed_star_goes_to_another` | a star whose deadline passed (set in the database) goes to another account; the late result is still taken while it is needed, and the copy handed out meanwhile is told it is gone and drops its work |
| `e2e_unlink_frees_the_work_and_kills_the_token` | `unlink` frees the star at once and the token gets 401; a computer removed on the account page is told to link again; compute tokens and reader sessions never stand in for each other |
| `e2e_plain_build_refuses_server_and_bucket` | the build without the `e2e` feature has no `--server` and no `--bucket` |
| `e2e_sampled_task_goes_to_verifier` | a sampled task goes to the verifier even with nothing found |
| `e2e_link_by_code` | `link` with the real device-code flow (approved by SQL), the token file, `status`; a verifier link approved by an account that is not listed is refused |
| `e2e_bucket_redirect_and_bad_file` | a redirect from the bucket is not followed; a file that is not the star's light curve is fetched once more, then the star is given back as a bad file; the account that gave it back never gets it again, so another account takes it |
| `e2e_lost_claim_answer_gets_the_same_star_back` | the relay loses the answer to a claim (the site handed out a star): the next claim, in the same run or at the next start after the program was killed, carries the same key from `claim.json` and gets the same assignment, never a second one; `status` lists the star the site counts as held; a claim record of an older program (no key) leads to the held star being given back as `stopped` at the next start |
| `e2e_engine_mismatch_exits_3` | a campaign for another engine ends `work` with exit code 3; protocol versions (426) and tokens (401) |
| `e2e_library_drives_the_loop` | the work loop run inside the test through the `naturae-client` library, as the desktop app runs it: every star goes through the same events in the same order (claimed, downloading, downloaded, searching, analysed, sent), each report is the engine's own and its digest is the one the site stored. With `E2E_WRITE_FIXTURES=1` it writes the events (light-curve bytes replaced by their SHA-256) and the computer's `me` to `crates/naturae-app/tests/fixtures/events/`, for the app's tests |
| `e2e_demo_wiki_is_served` | the site started on the demo wiki (`tools/e2e/wiki-demo`, through the harness's content option) serves each of its fifteen pages by the reading API and as a web page, a page of each status with the site's words for it, the subjects with their counts, a subject's outline, the search, the most-read list and a figure; the folder carries its credit |
| `e2e_app_world` | not a check: the world of `app-demo.sh` (below). It sets up a site, a bucket, a campaign and a linked computer, writes the app's arguments to `world.env`, and plays a second volunteer and the verifier until a file `stop` appears. It does this only with `E2E_APP_WORLD=1`, which `app-demo.sh` sets; in `run.sh` it ends at once |

## The demo world

```sh
tools/e2e/app-demo.sh <site-checkout>
E2E_DATA_DIR=<folder of real light curves> tools/e2e/app-demo.sh <site-checkout>
tools/e2e/app-demo.sh --link-by-code <site-checkout>
```

The same preamble as `run.sh` (site build, a database of its own,
cleanup), then `e2e_app_world` builds one world and leaves it running: a
campaign "Demo campaign on this computer" of pi Mensae, twenty quiet
stars and, with `E2E_DATA_DIR`, up to `E2E_DEMO_REAL` (default 16) real
light curves from that folder, two copies a star, and one linked volunteer
computer whose token is in a file. The script then starts the desktop app
on it, built with its `e2e` feature into `target/demo` (the plain build in
`target/release` is left alone), and you watch it take the stars and send
the reports.

The site of the demo serves the demo wiki, `tools/e2e/wiki-demo`: fifteen
real pages of the wiki with their figures (its `CREDITS.txt` gives the
licence, the source commit and what was changed), three of them with
another status so that every label can be seen: "In review" on *Ideal gas
processes*, "Reviewed by A. Reviewer" (nobody: the name is made up) on
*Fourier series* and *Clausius statement*. The app's Read screens list
them; a page opens in your browser on the test site. As the world starts,
a few readers open five of the pages, so "most read" has an order: the
site adds readings to its counts once a minute, so the list is empty for
about the first minute. A link in a page to a page that was not copied is
shown by the site as a page not written yet, and such a link points to
the wiki's repository on GitHub: do not follow it if the demo is to stay on
this computer. `E2E_CONTENT_DIR=<folder>` serves another wiki, laid out as
the content repository (`content/`, `figures/`, `katex-macros.json`). The
scenarios of `run.sh` keep the site's own small fixture, except
`e2e_demo_wiki_is_served`.

Meanwhile the world plays the rest of the campaign with the command-line
program, one run at a time: a second volunteer, on another account, does
one star and then rests `E2E_DEMO_PACE` seconds (default 15; it takes its
three computers in turn, so none comes near the site's limit of 60 claims
an hour), and whenever a star with a signal waits for its check, the
verifier checks it (only then: with no check waiting, a verifier would take
a plain copy, and a verifier's copy settles a star alone). The app is never
slowed. So a star is confirmed once both copies match (and, with a signal,
once it is checked), and the app's "confirmed" count and its agreement move
while you watch: about six minutes without real curves, longer with them.
When the app has done every star it can take, it waits and says why, as it
would on naturae.wiki.

With `--link-by-code` the app's computer is not linked when the app opens.
The window offers to connect it; "Connect this computer" asks the test site
for a short code with the real device-code flow and shows it, and the app
opens the test site's `/link` page in your browser (there is nothing to do
on it: nobody is signed in there). The world approves every pending code by
SQL once it is five seconds old, as `e2e_link_by_code` does, the app
receives its token, keeps it in the token file of the run, and waits: no
star is taken before "Start working". The world's log (`world.log`, kept
with `E2E_KEEP=1`) names each link it approved.

Quit the app (Quit in the menu of its menu-bar icon or in the panel under
it, or Cmd-Q; closing its window leaves it working), press Ctrl-C, or send the script a
SIGTERM; the script then stops the app, the site and the second volunteer,
drops the database and removes its folder. `E2E_DEMO_APP=<program>` runs
another program with the app's arguments instead of the app, to check the
script without opening a window. Nothing reaches naturae.wiki, the real bucket or the OS keychain:
that build of the app has no way to name the real site (its `--server`
must be a loopback address and is required), and it says "test site" in
its window.

## What it does not exercise

- approving a link in a signed-in browser on `/link`, and signing in at all;
- the OS keychain (every connection uses `--token-file`);
- the real bucket, TLS, proxies, and a download that takes minutes;
- Windows and Linux (the tests are `cfg(unix)` and were only run on macOS);
- many volunteers at once, long campaigns, and a deadline that really
  passes (two days at the least: the scenario moves it in the database);
- the release build volunteers download (the plain build here is a debug
  build of the default features);
- the real waits while computing is paused (minutes, up to an hour): the
  unit tests of `work.rs` check them in simulated time;
- a program killed in the very instant between the site's answer to a claim
  and its own state write (the scenario loses the answer on the way
  instead, which leaves the program in the same place; the unit tests of
  `work.rs` simulate the crash itself).

While a scenario runs, its site listens on every interface of this machine
on a random port, with an empty database of its own and a key that exists
only for that run. The harness cannot make it bind `127.0.0.1`: the site's
`serve` binds `("0.0.0.0", PORT)` with no setting for the address (only
`PORT` is read). A setting such as `NATURAE_BIND=127.0.0.1` on the site's
side would let the harness close that; until then, run it on a machine
whose firewall does not expose random ports, or on a network you trust.

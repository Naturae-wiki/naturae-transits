# Coordinator runbook and closed-test plan

This is for the owner of the site (naturae.wiki) and the verifier. It says how to switch volunteer computing on, who may use it, how to run a campaign, what to watch, and how the closed test goes in four stages.

Words used here:

- **The owner**: the person who runs the server and edits its environment file.
- **The verifier**: an account on the verifier list. Its verifier computer may upload, pause and close campaigns, and it computes the checks. It is usually the owner's own account, but it does not have to be.
- **A tester**: a volunteer invited to the closed test.
- **The site**: the server of the other repository (`src/compute` there). **The program**: `naturae-transits`, from this repository.

Everything in this test is experimental. A signal in a report is not a planet. Nothing is shown to the public.

Every statement below was checked against the site's code (`src/compute/`, migrations 0011, 0012 and 0013, `deploy/README.md`) and this repository's `main.rs`, `docs/volunteer-quickstart.md` and `tools/e2e/README.md`. Run each SQL query once on a scratch copy before you rely on it in production.

## 1. The settings (environment variables of the site)

They go in `/etc/naturae/naturae.env`. Both slots (`naturae-blue` and `naturae-green`) read that same file (`env_file` in the compose file). Each is a comma-separated list of account ids (UUIDs); spaces are ignored.

| Variable | Meaning |
| --- | --- |
| `NATURAE_COMPUTE` | `on` switches volunteer computing on. Unset or empty: off, and every compute path is a plain 404. Any other value stops the server at start. It also needs reader accounts (`NATURAE_DATABASE_URL`); without them the site logs `compute: off (needs accounts)`. |
| `NATURAE_COMPUTE_ACCOUNTS` | The closed test. When it is set, only these accounts may link a computer or use one. Set but empty means nobody. **When it is not set at all, every signed-in account may take part.** |
| `NATURAE_COMPUTE_VERIFIERS` | Accounts that may approve a verifier link. Only a computer linked with the verifier scope by one of them may upload, pause, resume or close campaigns, and list disputed tasks. |
| `NATURAE_COMPUTE_BLOCKED` | Accounts whose computers get 403 `blocked`, and which cannot link. |
| `NATURAE_COMPUTE_CLEARED_ENGINES` | Engine strings (for example `transit-core 0.5.0`) allowed in campaigns that are not experimental. **Leave it unset for the whole closed test.** |

A malformed UUID stops the server at start. The deploy health check then keeps the old version live.

### The exact settings for the closed test

Set exactly these three, and nothing else for compute:

```
NATURAE_COMPUTE=on
NATURAE_COMPUTE_ACCOUNTS=<every tester's account id, the verifier's included>
NATURAE_COMPUTE_VERIFIERS=<the verifier's id>
```

Read the three names again, letter by letter, before you restart. A misspelt `NATURAE_COMPUTE_ACCOUNTS` is the same as not setting it, and it opens the test to every signed-in account. The verifier's id must be in `NATURAE_COMPUTE_ACCOUNTS` too, or the verifier cannot link a computer.

### Restart, then read the log

Both slots read the same file, so a change of the list needs a restart of the live slot. Use the site's own procedure (`deploy/README.md`, "Rotating secrets"). It starts the live version again in the other slot, with no downtime, and stops the old one:

```bash
ssh <the server>
sudo nano /etc/naturae/naturae.env      # or any editor: change the three lines
live=$(cat /var/lib/naturae-deploy/active)
sudo naturae-deploy "$(sudo sed -n "s/^NATURAE_TAG_${live^^}=//p" /opt/naturae/.env)"
```

Then read the start-up lines of the new live slot:

```bash
cd /opt/naturae
live=$(cat /var/lib/naturae-deploy/active)
sudo docker compose logs --tail 300 naturae-$live | grep 'compute:'
```

What the lines say (the words come from `src/compute/settings.rs` and `src/main.rs`):

| Line | Meaning |
| --- | --- |
| `compute: closed test, 3 accounts, 1 verifier` | Right. The numbers must be the ones you expect (it says `1 account` and `1 verifier` in the singular). |
| `compute: OPEN to every account, 1 verifier` | **Wrong for the test.** `NATURAE_COMPUTE_ACCOUNTS` is not set, probably misspelt. The site logs this line as a warning. Fix the file and restart again at once. |
| `compute: verifier <id> is not in NATURAE_COMPUTE_ACCOUNTS, so it cannot link or use a computer` | Add that id to `NATURAE_COMPUTE_ACCOUNTS`. |
| `compute: off` | `NATURAE_COMPUTE` is not `on`. |
| `compute: off (needs accounts)` | Compute is on but the accounts database is not. |

If the count after `closed test` is not the number of ids you wrote, a name or a comma is wrong.

### Checks after every restart

- [ ] The start-up line says `closed test`, with the right numbers of accounts and verifiers.
- [ ] An account that is not on the list is refused at `/link`: it starts `naturae link`, enters the code on `https://naturae.wiki/link`, and the site answers 403 with "The closed test is full."
- [ ] A volunteer token gets 403 on `POST /api/v1/compute/campaigns`. With a volunteer link made with `--token-file` (the second line of that file is the token):

```bash
curl -s -o /dev/null -w '%{http_code}\n' -X POST https://naturae.wiki/api/v1/compute/campaigns \
  -H "Authorization: Bearer $(tail -n 1 ~/.config/naturae-volunteer-token)" \
  -H "Naturae-Compute-Protocol: 1" -H "Content-Type: application/json" -d '{}'
```

The answer must be `403`.

## 2. Find an account id

The owner reads ids from the accounts database. The accounts database is the `postgres` container; run `psql` in it:

```bash
cd /opt/naturae
sudo docker compose exec postgres psql -U naturae -d naturae
```

```sql
select a.id, a.display_name, i.github_login
from accounts a join identities i on i.account_id = a.id
order by a.created_at;
```

A tester who signed in with Google or Apple has no `github_login`, and may have no `display_name`. Ask them to set a display name on `/account` first, or to tell you the time they signed in, and look at `accounts.created_at` and `accounts.last_seen_at`. Never copy an id by memory: copy and paste it, and check the UUID has 36 characters.

This list shows display names and logins. It is for the owner only. Do not paste it in a chat, an issue or a document.

## 3. Rules for testers and the verifier

Tell every tester, before they start:

- Do not merge sign-ins (adding a second sign-in method that already belongs to another account) during the test. A merge drops the merged account's computers and credit.
- Do not delete and recreate your account during the test. The new account has a new id, which is not on the list. (Deleting once, to try it, is a step of stage 3, and the owner decides when.)
- Results you send are published under CC BY 4.0 without your name, even after you delete your account.

Rules for the verifier:

- Approve a verifier link on `/link` only for a code that you have just started yourself with `naturae link --verifier`, and type the code by hand. Never approve a code someone sent you, or that you followed from a message or a link.
- A verifier token can finish tasks (its result is trusted without a second copy), and upload, pause and close campaigns. `closed` cannot be undone. Keep that token in the keychain or in a file with mode 0600, and never put it in a script that others can read.

## 4. Campaigns

A campaign is a list of stars (TIC numbers, with the sectors to search) and the engine version and parameters to search them with. Every campaign of the closed test is experimental: that is what `campaign build` writes unless it is given `--public`, and `campaign upload` refuses any other file without `--confirm-public`. Do not use those two options before stage 4 (section 6).

### Before you upload

- [ ] **Every (star, sector) in the file has a 2-minute light curve** in the public TESS bucket. `campaign build` with `--all-sectors --max-sector N` looks in the bucket for you (one listing per star and sector) and leaves out stars that have none. With the sectors taken as listed it does not look. A star whose file is missing is given back as a bad file by every computer; three different accounts parking it as `disputed` (see section 7) costs the test time.
- [ ] The engine in the file (for example `transit-core 0.5.0`) is the one in the build you gave the testers. A computer of another engine ends `work` with exit code 3 and gets no stars.
- [ ] `copies` is `2`. With 3, all three copies must agree, so one flaky result makes the task disputed.
- [ ] `deadline_hours` is at most `48`.
- [ ] `verify_permille` is not `0`. The default is 100 (one agreed star in ten goes to the verifier anyway). A campaign with 0 is never checked unless a star has signals.
- [ ] The name is lower-case letters, digits and dashes (1 to 64 characters) and has not been used before. A used name is refused with 409.

### Build, upload, pause, resume, close

All from the verifier's computer, with the verifier link made (section 6, stage 2). These commands use the verifier connection by themselves. Add `--token-file FILE` to each when the token is in a file.

```bash
naturae campaign build --name my-campaign --title "Test: known planets" \
  --targets stars.csv --copies 2 --verify-permille 100 --deadline-hours 48 \
  --out my-campaign.json
naturae campaign upload my-campaign.json
naturae campaign pause my-campaign
naturae campaign resume my-campaign
naturae campaign close my-campaign
```

- `stars.csv` has lines `tic,sector,...`; extra columns are ignored. Add `--all-sectors --max-sector N` to probe the bucket instead of using the sectors of each line.
- Pause stops handing out stars; copies already out can still come back. Resume hands them out again.
- **Close is final.** A closed campaign hands out nothing, takes no more results, and cannot be opened again. Its state changes only by SQL, and nothing in the code supports that. Pause instead when you are not sure.
- The first campaign of the test is already built: `validation/campaigns/known-planets-test-1.json` (100 stars, engine `transit-core 0.5.0`, copies 2, `verify_permille` 100, 48 hours, experimental). Read the file once more before you upload it: it is the example for the checks above.

### Public statistics

`/api/v1/compute/stats` and the public numbers leave out experimental campaigns completely (not listed, and not in any total). Nothing of this test shows up on the public site. Expect empty public numbers until a non-experimental campaign exists, which stage 4 requires.

## 5. What to watch (SQL)

Run these in `psql` as in section 2. All of them only read, except where it says so. `<name>` is the campaign name.

**Progress of one campaign** by task state. States are `open`, `verifying` (waiting for a verifier), `done` and `disputed` (waiting for a person):

```sql
select t.state, count(*)
from compute_tasks t join compute_campaigns c on c.id = t.campaign_id
where c.name = '<name>'
group by t.state order by t.state;
```

**All campaigns at once:**

```sql
select c.name, c.state,
       count(*) filter (where t.state = 'open')      as open,
       count(*) filter (where t.state = 'verifying') as verifying,
       count(*) filter (where t.state = 'done')      as done,
       count(*) filter (where t.state = 'disputed')  as disputed
from compute_campaigns c left join compute_tasks t on t.campaign_id = c.id
group by c.name, c.state order by c.name;
```

**Tasks stuck in `verifying` or `disputed`**, oldest result first. Look at this at least once a day during the test:

```sql
select c.name, t.tic, t.state, max(a.submitted_at) as last_result
from compute_tasks t
join compute_campaigns c on c.id = t.campaign_id
left join compute_assignments a on a.task_id = t.id and a.submitted_at is not null
where t.state in ('verifying', 'disputed')
group by c.name, t.tic, t.state, t.id
order by last_result nulls first;
```

A task in `verifying` needs a verifier computer running `naturae work --verifier` (see section 6). If the verifier's computer is off, those tasks wait; that is normal. A `verifying` task that waits for days with the verifier working is not.

**`verifying` tasks that no verifier may take now.** A verifier computer may check a task when nobody holds a check of it now, its account has not sent a copy of that star, and its account has not given the star back in the last 24 hours:

```sql
select c.name, t.tic
from compute_tasks t join compute_campaigns c on c.id = t.campaign_id
where c.state = 'active' and t.state = 'verifying'
  and not exists (select 1 from compute_assignments a
      where a.task_id = t.id and a.role = 'verify'
        and a.submitted_at is null and a.released_at is null
        and a.device_id is not null and a.deadline > now())
  and not exists (select 1 from compute_devices d
      where d.scope = 'verifier' and d.engine = c.engine
        and not exists (select 1 from compute_assignments a
            where a.task_id = t.id and a.account_id = d.account_id
              and a.role = 'copy' and a.submitted_at is not null)
        and not exists (select 1 from compute_assignments a
            where a.task_id = t.id and a.account_id = d.account_id
              and a.released_at > now() - interval '24 hours'))
order by c.name, t.tic;
```

A task listed because of a give-back comes back after a day. A task listed because every verifier account sent a copy of it waits for ever: add a verifier account that has not searched it (section 6, stage 2). The query cannot see the site's settings: an account that is no longer on `NATURAE_COMPUTE_VERIFIERS` still counts here, so remove its rows in `compute_devices` as section 7 says. `d.engine` is the engine the computer last used; a computer with an older program counts only after it updates.

**`open` tasks that no linked computer may take now.** Nobody holds a copy now, and every account with a linked computer is barred from the star: for good if it has sent a result for it (a copy or a check), for 24 hours if it held the star and did not answer (24 hours from the give-back, or from the deadline if it was never given back):

```sql
select c.name, t.tic
from compute_tasks t join compute_campaigns c on c.id = t.campaign_id
where c.state = 'active' and t.state = 'open'
  and not exists (select 1 from compute_assignments a
      where a.task_id = t.id and a.role = 'copy'
        and a.submitted_at is null and a.released_at is null
        and a.device_id is not null and a.deadline > now())
  and not exists (select 1 from compute_devices d
      where d.engine = c.engine
        and not exists (select 1 from compute_assignments a
            where a.task_id = t.id and a.account_id = d.account_id
              and (a.submitted_at is not null
                   or a.released_at > now() - interval '24 hours'
                   or (a.released_at is null and a.deadline > now() - interval '24 hours'))))
order by c.name, t.tic;
```

A star listed here needs a new account. With few testers, the last copies of a campaign end up here; that is expected. The same limits as the query above apply (settings and engine).

**Disputed tasks**, by route (needs the verifier's token; it shows campaign, TIC and the results with their digests):

```bash
curl -s https://naturae.wiki/api/v1/compute/admin/disputed \
  -H "Authorization: Bearer $(tail -n 1 ~/.config/naturae-verifier-token)" \
  -H "Naturae-Compute-Protocol: 1"
```

(That is the token file of a verifier link made with `--token-file`; it lists at most 100 tasks.) Or by SQL:

```sql
select c.name, t.tic, t.sectors, t.finished_at
from compute_tasks t join compute_campaigns c on c.id = t.campaign_id
where t.state = 'disputed'
order by t.finished_at, t.id;
```

**Everything about one task:** its copies, who sent what, and what was given back:

```sql
select a.id, a.role, a.account_id, a.platform, a.client, a.report_sha256, a.outcome,
       a.submitted_at, a.released_at, a.release_reason, a.missing_sectors, a.files
from compute_assignments a
join compute_tasks t on t.id = a.task_id
join compute_campaigns c on c.id = t.campaign_id
where c.name = '<name>' and t.tic = <tic>
order by a.claimed_at, a.id;
```

`outcome` is `pending`, `agreed`, `outvoted`, `verified`, `refuted` or `trusted`. `release_reason` is `stopped`, `bad_file`, `refused_task` or `no_space`.

**Per-account outvoted and refuted counts.** An account with many of them is a computer that gives wrong results (or a platform that differs):

```sql
select account_id,
       count(*) filter (where outcome = 'outvoted') as outvoted,
       count(*) filter (where outcome = 'refuted')  as refuted,
       count(*)                                     as results
from compute_assignments
where submitted_at is not null
group by account_id
order by 2 desc, 3 desc;
```

(`account_id` is empty for the results of deleted accounts.)

**Cross-platform agreement.** First by platform and outcome, as the plan says:

```sql
select platform, outcome, count(*)
from compute_assignments
where submitted_at is not null
group by 1, 2 order by 1, 2;
```

Then pair by pair: for every task, each two copies computed on different platforms, and whether their digests are equal. This is the number that goes into `validation/COMPUTE-TEST.md`:

```sql
select least(a.platform, b.platform)    as platform_a,
       greatest(a.platform, b.platform) as platform_b,
       count(*)                                          as pairs,
       count(*) filter (where a.report_sha256 = b.report_sha256) as same_digest
from compute_assignments a
join compute_assignments b on b.task_id = a.task_id and a.id < b.id
where a.role = 'copy' and b.role = 'copy'
  and a.submitted_at is not null and b.submitted_at is not null
  and a.platform <> b.platform
group by 1, 2 order by 1, 2;
```

The rate is `same_digest` divided by `pairs`. Platform names are those the program sends: `macos-aarch64`, `linux-x86_64`, `windows-x86_64`.

**Copies held now** (live copies not yet answered), and by how many computers:

```sql
select count(*) as copies_held, count(distinct device_id) as computers
from compute_assignments
where submitted_at is null and released_at is null
  and device_id is not null and deadline > now();
```

**Computers of one account:**

```sql
select id, label, scope, platform, client, engine, last_used_at
from compute_devices where account_id = '<account id>';
```

**What the site logs** (in the live slot's log, target `compute`): `claimed`, `claim repeated` (a computer asked again with the same claim key, because the first answer was lost or the program stopped before it kept it, and got the same assignment back; fields `assignment`, `task`, `device`), `released`, `campaign created`, `campaign state`, `cleanup` once an hour, and a warning `given back as a bad file by too many accounts: disputed`. Any other `compute` warning or an error is a finding to write down.

## 6. The four stages

### Stage 1. Merge dark

The site branch is merged with `NATURAE_COMPUTE` unset. The migrations run (tables `compute_*`). Every compute path answers a plain 404.

- [ ] The site's CI is green.
- [ ] The owner has reviewed the merge.
- [ ] After the deploy, `compute: off` is in the log and `curl -s -o /dev/null -w '%{http_code}\n' https://naturae.wiki/link` prints `404`.

Move on when all three are true.

### Stage 2. Verifier only

Only the verifier's account is on both lists.

**The verifier's account runs only `work --verifier`. It never links a volunteer computer.** The site never lets a verifier check a star that its own account has already sent as a copy (from any of its computers). So if the only verifier account also sends copies from a volunteer computer, every star of that account that needs a check (stars with signals, and the sampled ones) stays `verifying` for ever: no other verifier can take it. If one person wants to be both a tester and the verifier, they need a second account for the volunteer computer.

What `work --verifier` does: it asks for a check first. When there is none, the site gives it an ordinary open star, and the verifier's result finishes that star alone, as a trusted copy (outcome `trusted`), with no second copy. So in stage 2, with one account, `work --verifier` is all you need: each star of a campaign with `copies: 2` is finished by the verifier alone. Those stars give no agreement data, which is fine for this stage.

1. Set the three variables of section 1 (the same id in `ACCOUNTS` and `VERIFIERS`). Restart. Do the checks of section 1.
2. On the verifier's Mac, build the program (see `docs/volunteer-quickstart.md`) and link it once, as a verifier. Type the code by hand into `https://naturae.wiki/link`:

```bash
naturae link --verifier --name "verifier"
```

3. Upload the first campaign and start working:

```bash
naturae campaign upload validation/campaigns/known-planets-test-1.json
naturae work --verifier
```

4. Let it run for a day. Watch section 5.

Checklist:

- [ ] 100 tasks are `done` in `known-planets-test-1`, none `disputed`.
- [ ] No error in the site's `compute` log lines.
- [ ] `/account` lists the verifier computer.
- [ ] The account export (`/api/v1/me/export`, signed in) has it under `compute`, `computers`.

Move on when all four are true.

### Stage 3. Closed test

1. Add up to five testers' account ids to `NATURAE_COMPUTE_ACCOUNTS`. Keep the verifier's id in it. Restart. Do the checks of section 1.
2. Give each tester the program and `docs/volunteer-quickstart.md`. There is no installer: see section 8 for macOS and Windows. Tell them the rules of section 3.
3. Each tester runs `naturae link`, then `naturae work`. Ask for testers on at least three platforms among macOS arm64, Linux x86_64 and Windows x86_64.
4. Campaigns use `copies: 2`, so every star is computed twice on different accounts, usually on different machines.
5. Watch section 5 every day. Keep a list of what you find.
6. Do not leave `work --verifier` running all the time in this stage. Each open star it takes is finished alone as a trusted copy, and that star then gives no pair of copies for the agreement rate. Run it now and then, for example once a day, so that it takes the tasks waiting in `verifying` and ends:

```bash
naturae work --verifier --no-wait --max-tasks <n>
```

`--no-wait` ends the run when the site has no star to give; it does not end it while open stars remain, because the site gives open stars to a verifier too. So set `<n>` to the number of `verifying` tasks (progress query of section 5). The site gives checks first, so those `<n>` results are checks as long as there are checks to give.

Checklist:

- [ ] At least 500 results (`select count(*) from compute_assignments where submitted_at is not null;`).
- [ ] Results from at least three platforms (`select platform, count(*) ... group by 1` in section 5).
- [ ] The cross-platform agreement rate (pair-by-pair query of section 5) is written into `validation/COMPUTE-TEST.md`, with the counts it comes from. Exact digest equality is the rule (D9 of the plan). If it is below 100 %, the next step is a design note on a tolerance in the verifier, not a change to the site.
- [ ] One tester has tried **account export** (`/api/v1/me/export`) and **account deletion** once, and the owner has seen that their results stay, without the account.
- [ ] No open finding from Task 11 (the review).
- [ ] The three numbers for the closed-test report are in `validation/COMPUTE-TEST.md`: results processed, cross-platform agreement rate, disputes and their causes.
- [ ] The owner says go.

Move on (to the report, not to stage 4) when all are true.

**What actually happened (recorded 2026-12-24).** This stage was not run as written. There was no test with five testers on three platforms, the 500 results were not reached, and `validation/COMPUTE-TEST.md` was never written: there is no closed-test report, and no agreement rate measured across platforms. The site was tried end to end with one account on one Mac, against the test campaign (100 stars, all confirmed). The owner then chose to go to stage 4 with that. The cross-platform agreement of copies is therefore measured on the public campaigns, by the verifier, as results come in: the pair-by-pair query of section 5 gives it at any time.

### Stage 4. Wider

Not in phase 2. To open beyond the closed list, all of these are needed:

- [ ] The engine's validation verdict is cleared for the campaign's engine version: `validation/REPORT.md` for that version says every criterion passes, and `NATURAE_COMPUTE_CLEARED_ENGINES` lists that engine string.
- [ ] A campaign that is not experimental (below).
- [ ] Signed installers (phase 3). `.github/workflows/release.yml` builds the programs for macOS, Windows and Linux into a draft release of `Naturae-wiki/naturae-downloads`, but **unsigned**: that does not tick this box.
- [ ] The owner's decision.

**What was decided instead (recorded 2026-12-24).** The owner chose on 2026-12-16 to ship **unsigned** builds first and buy the signing certificates later. The programs are signed only ad hoc on macOS and not at all on Windows. `docs/volunteer-quickstart.md` and the release notes say how to open them, and to check each file against `SHA256SUMS` first. The box above stays unticked. The other three were done: engine cleared, public campaign, owner's decision.

For engine `transit-core 0.5.0`, `validation/REPORT.md` (2026-12-10) says all twelve criteria pass. Read its limits too.

When the report, the installers and the owner's decision are in place, in this order:

1. On the site, set `NATURAE_COMPUTE_CLEARED_ENGINES=transit-core 0.5.0` and restart (section 1). Without it the site refuses the campaign with 422 `engine_not_cleared`. Opening to every signed-in account is a separate step: it means removing `NATURAE_COMPUTE_ACCOUNTS`.
2. Build the campaign with `--public` and read the file: `"experimental"` is `false`, `"engine"` is the cleared string. The checks of section 4, "Before you upload", hold here too.
3. Upload it with `--confirm-public`. The program refuses a public campaign of any engine but its own, confirmed or not.

```bash
naturae campaign build --name my-public-campaign --title "TESS: first search" \
  --targets stars.csv --copies 2 --verify-permille 100 --deadline-hours 48 \
  --public --out my-public-campaign.json
naturae campaign upload my-public-campaign.json --confirm-public
```

From then on the campaign is in the public statistics (section 4). A signal is still not a planet.

#### The first public campaign, ready: `tess-s80-bright-1`

The file is built and checked: `campaigns/tess-s80-bright/tess-s80-bright.json`. It was **uploaded on 2026-12-24** as `tess-s80-bright-1`, after the owner's go. The campaigns after it come from the queue (`docs/campaign-feed.md`). 200 bright stars of sector 80 that are not in the TOI table, chosen by a method written before the list was built (`campaigns/tess-s80-bright/README.md`). Engine `transit-core 0.5.0`, `"experimental": false`, `copies` 2, `verify_permille` 100, `deadline_hours` 48. Every star has its sector-80 2-minute light curve in the bucket: each one was downloaded and read when the list was made.

The steps, in this order, once the owner has decided to open stage 4:

1. Read `campaigns/tess-s80-bright/README.md`, then the head of the file: `jq '{name, engine, experimental, copies, verify_permille, deadline_hours, stars: (.tasks | length)}' campaigns/tess-s80-bright/tess-s80-bright.json` must show `tess-s80-bright-1`, `transit-core 0.5.0`, `false`, `2`, `100`, `48`, `200`.
2. On the server, add `NATURAE_COMPUTE_CLEARED_ENGINES=transit-core 0.5.0` to the site's settings file, restart as in section 1 ("Restart, then read the log") and do the checks after every restart. Leave `NATURAE_COMPUTE_ACCOUNTS` as it is unless you also want to open to every signed-in account.
3. On the verifier's computer, with a program of engine `transit-core 0.5.0`, from the repository's folder:

   ```bash
   naturae campaign upload campaigns/tess-s80-bright/tess-s80-bright.json --confirm-public
   ```

4. When the release is published (`v0.1.1` on `Naturae-wiki/naturae-downloads`; publishing alone does not show the download links on the site), set `NATURAE_COMPUTE_DOWNLOAD_URL=https://github.com/Naturae-wiki/naturae-downloads/releases/latest` on the server and restart as in section 1. That address always leads to the newest app release, so keep `v*` marked as Latest, never `cli-v*`. Until it is set the site shows no download link (see the website's `deploy/README.md`).
5. Watch the first results with the queries of section 5. If something is wrong, `naturae campaign pause tess-s80-bright-1` (not `close`, which is final).

When the agreed results are in, compare them with the records made when the list was built (`campaigns/tess-s80-bright/records.json`): a star whose agreed result differs from its record is a reproducibility problem to look into.

Before stage 4 every campaign is experimental, and every signal is shown only to its finder as "experimental engine, not a candidate".

## 7. Problems, and what to do

### Block an account

Add its id to `NATURAE_COMPUTE_BLOCKED` and restart. Its computers get 403 `blocked` and it cannot link. This does not remove its results or its live copies.

### Remove a tester or a verifier

Remove the id from `NATURAE_COMPUTE_ACCOUNTS` (and from `NATURAE_COMPUTE_VERIFIERS` for a verifier) and restart. Then **delete their rows in `compute_devices`**. If you do not, their live copies stay held until their deadline (up to 48 hours) and nobody else gets those stars:

```sql
delete from compute_devices where account_id = '<account id>';
```

Deleting a computer frees its unanswered copies at once; its results stay.

### A disputed task

A task is `disputed` when copies cannot agree (three copies, no two alike), or when three different accounts gave the star back as a bad file (the site logs `given back as a bad file by too many accounts: disputed`). The task keeps its results. **There is no route to reopen a disputed task**, and nothing resolves it by itself. It only waits.

What to do:

1. Look at it with the "everything about one task" query of section 5. See whether it is three digests, or three `bad_file` releases.
2. For a disagreement: recompute the star with the program from the files named in the results (`files` has `sector`, bucket `key`, `sha256` and size of each file), and compare the reports field by field:

```bash
naturae fetch --tic <tic> --sectors <sectors> --dir ./recompute
naturae analyze --out mine.json ./recompute/<tic>/*.fits
cd /opt/naturae
sudo docker compose exec -T postgres psql -U naturae -d naturae -At \
  -c "select report from compute_assignments where id = '<assignment id>'" > theirs.json
diff <(jq -S . mine.json) <(jq -S . theirs.json)
```

   (`fetch` and `analyze` write to the folder you name; run them in an empty folder.) The report is stored as the engine wrote it, and `report_sha256` is its SHA-256. `psql` adds a final newline, so check the digest on the text without it.
3. For a bad file: fetch the same files, and see whether the engine says the file is bad. A star with no 2-minute file is a mistake in the campaign file (see "Before you upload").
4. Write the cause in `validation/COMPUTE-TEST.md`: which platforms, which fields differ.
5. If many tasks are disputed, `pause` the campaign first and look for the cause before more stars are handed out.

Do not change `compute_tasks` by hand during the test unless the owner decides it, and write down what was changed and why. The site has no supported way to do it.

### A star that stays reserved

The program now sends a key with each claim and keeps it before it asks. If the answer is lost, or the program stops before it keeps the star, it asks again with the same key at the next start and the site gives the same star back (`claim repeated` in the log). So a crash no longer leaves a star reserved. A star still stays reserved until its deadline (at most 48 hours; then it frees itself) when an old program with no key was used, the site is an old one without migration 0013, or the program's state folder was lost (deleted, or a new `--state-dir`). The held-copies query of section 5 shows them.

## 8. Run an unsigned build on macOS and Windows

There is no installer and nothing is signed. A program you build on your own machine (`cargo build --release -p naturae-transits`) runs normally. A program someone sends you is marked as downloaded, and the system will stop it the first time. The owner tells testers this:

**macOS.** If the system says the program "cannot be opened" or "is damaged", remove the quarantine mark by hand. In Terminal, in the folder with the program:

```sh
xattr -d com.apple.quarantine ./naturae
chmod +x ./naturae
./naturae --version
```

For a whole folder: `xattr -dr com.apple.quarantine <folder>`. Only do this for a build you got from the owner and that matches the checksum the owner gave you (`shasum -a 256 naturae`). The same program also runs if you build it yourself.

**Windows.** SmartScreen may say "Windows protected your PC". Click "More info", check the name is `naturae.exe`, then "Run anyway". Or open PowerShell in the folder and run:

```powershell
Unblock-File .\naturae.exe
.\naturae.exe --version
```

Check the file first: `Get-FileHash .\naturae.exe -Algorithm SHA256` must equal the checksum the owner gave you. If your antivirus program deletes it, tell the owner; do not switch the antivirus off.

**Linux.** Nothing to unblock: `chmod +x naturae`.

Then `naturae link` and `naturae work` as in `docs/volunteer-quickstart.md`.

## 9. Known open points (not fixed yet)

Know these before you widen the test. None is a reason to stop the closed test, and all are for after it.

- **Per-address limits** are keyed by the full IPv6 address, so a person with a whole IPv6 range can pass them.
- **Hoarding**: the limits on how many copies one computer (4) and one account (16) may hold are the only guard. A volunteer can still keep copies until their deadline.
- **Verifier-link phishing**: the only protection is the verifier's own care (section 3). Nothing else stops an approval of a link started by someone else.
- **A star reserved by a lost claim**: only an old program, an old site or a lost state folder still leaves it reserved until its deadline (section 7).

## 10. Short list for the owner

Things only the owner can do. Put each on your own list:

- [ ] Stage 1: review and merge the site branch; confirm `compute: off` after the deploy.
- [ ] Stage 2: set the three variables on the server, restart, read the log line, do the checks of section 1, link the verifier's computer (verifier scope only) and upload the first campaign.
- [ ] Stage 3: choose up to five testers, collect their account ids, add them, restart, send them the build and `docs/volunteer-quickstart.md`, and give the go or no-go.
- [ ] Before each restart: re-read the three variable names.

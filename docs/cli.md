# Command-line reference

The program is `naturae` (until December 2026 it was called `naturae-transits`; the Cargo package keeps that name, which is also the client name the site records). Ready-made archives for Linux, macOS and Windows are on the releases of `Naturae-wiki/naturae-downloads` (tags `cli-v*`, built by `.github/workflows/release-cli.yml`; `packaging/install.sh` installs one on Linux and macOS). To build it: `cargo build --release -p naturae-transits`; the binary is `./target/release/naturae`. This page is written from `crates/naturae-transits/src/main.rs` and the program's own `--help`. What the analysis does is in [engine](engine.md); what the validation commands measure is in [validation](validation.md).

```
naturae <COMMAND>
```

Global options: `-h, --help`, `-V, --version`. The version printed is the Cargo package version of the workspace, not the engine version. The engine version is the `algorithm` string in every report (`transit-core 0.5.0` in the source on this branch). Engine 0.5 passed all twelve pre-registered criteria on data it had never seen, on 2026-12-10; 0.4 was never sent to the held-out test. The report of 0.5 is `validation/REPORT.md` on the branch `engine-false-alarms`.

| Command | Purpose |
| --- | --- |
| `analyze` | Search the light curves of one star (files) or of many (`--tic-dir`). |
| `dump` | Write the cleaned light curve of one file as CSV. |
| `fetch` | Download 2-minute light curves of one star from the public TESS bucket. |
| `grid` | Print the engine's period grid for a baseline. |
| `validate` | Measure the engine: `planets`, `binaries`, `field`, `quiet`, `inject`. |
| `link` | Connect this computer to your naturae.wiki account with a short code. |
| `unlink` | Disconnect this computer from your account. |
| `status` | Show this computer and what it has sent. |
| `work` | Take stars from naturae.wiki, search them and send the reports back. |
| `campaign` | Build, upload and manage campaigns (a verifier connection). |
| `service` | Run `work` in the background at every start of this computer. |
| `search` | Search the pages of the wiki. |
| `read` | Read a page of the wiki in the terminal. |
| `subjects` | List the wiki's subjects, or the pages of one. |
| `popular` | The most read pages of the wiki in the last 30 days. |

Commands that download use the public TESS bucket `https://stpubdata.s3.amazonaws.com/`. The volunteer commands (`link`, `unlink`, `status`, `work` and `campaign upload`, `pause`, `resume`, `close`) also talk to `https://naturae.wiki/`. Only 2-minute light-curve files (`*-s_lc.fits`, not `fast-lc`) are used.

## Engine parameters file

`analyze` and every `validate` command take `--params <FILE>`. The file is JSON with **every** field of the engine's `Params`, in the form of the `params` object of a report. A partial file, a missing file and unknown field names are errors. Without the option the defaults are used ([engine](engine.md), section 10). The easy way to make a file is to copy the `params` object of a report and edit it. The choice fields are strings: `"detection_noise"` is `"Whole"` or `"MaskedPrimary"`; `"vetting_noise"` is `"Whole"`, `"MaskedPrimary"` or `"MaskedBoth"`. Since engine 0.5 the file must also hold the switches `"secondary_anywhere"` and `"phase_locked"` (`true` or `false`) and the five `PhaseLocked` thresholds `"phase_locked_corr_min"`, `"phase_locked_amp_ratio_min"`, `"phase_locked_min_cycles"`, `"phase_locked_bins"`, `"phase_locked_min_common_bins"`; a 0.4 parameters file is refused until they are added. `dump` and `grid` always use the defaults.

## `analyze`

```
naturae analyze [OPTIONS] [FILES]...
naturae analyze --tic-dir <DIR> [--out-dir <DIR>] [--jobs <N>] [--params <FILE>]
```

Files mode: give the SPOC light-curve files of **one** star, in any order. One report is written.

Directory mode: `--tic-dir` names a directory with one sub-directory of FITS files per star. Each sub-directory is analysed as one star and gives `<tic>.json`.

| Option | Meaning |
| --- | --- |
| `[FILES]...` | Light-curve files of one star. Required unless `--tic-dir` is given; cannot be combined with it. |
| `--tic-dir <DIR>` | Directory of star sub-directories. Cannot be combined with files or `--out`. |
| `--out <FILE>` | Files mode: write the report here instead of standard output. |
| `--out-dir <DIR>` | Directory mode only: where to write the `<tic>.json` reports. Default `.`; created if missing. |
| `--jobs <N>` | Directory mode only: stars analysed in parallel. Default: half the cores, at least 1. |
| `--params <FILE>` | Parameters file (see above). |

Output. The report is pretty-printed JSON (fields in [engine](engine.md), section 8). Since engine 0.5 every periodic signal also carries `secondary_anywhere_snr`, `secondary_anywhere_phase`, `phase_locked_corr` and `phase_locked_amplitude` (`null` when the rule is off or cannot be evaluated), and `flags` may hold `PhaseLocked`. In files mode the digest (SHA-256 of the report) is printed to standard error as `digest: <hex>`. In directory mode each star prints `<tic> digest: <hex>` to standard error. A failed star prints `error: ...`; after all stars are done the command fails if any failed. Errors name the file at fault: unreadable, not FITS, files of different stars, the same sector twice, no files, or an empty `--tic-dir`.

Examples:

```
naturae analyze data/261136679/*.fits --out report.json
naturae analyze --tic-dir data --out-dir reports --jobs 4
```

## `dump`

```
naturae dump <FILE> --csv <CSV>
```

Cleans one file with the default parameters ([engine](engine.md), section 1) and writes `time,flux,flux_err` rows to `<CSV>`. Fails if fewer than `min_points` usable points remain. Used for plots and for the astropy reference script.

## `fetch`

```
naturae fetch --tic <TIC> --sectors <S,S,...> --dir <DIR>
```

| Option | Meaning |
| --- | --- |
| `--tic <TIC>` | TIC identifier of the star. |
| `--sectors <LIST>` | Sectors to fetch, comma separated. Required. |
| `--dir <DIR>` | Download directory. Files go to `<DIR>/<tic>/`. |

For each sector the command looks up the 2-minute light curve in the bucket and downloads it, unless a readable copy is already there. It prints one line per sector: the path, or `no 2-minute file`. A download is checked as a valid light curve. The command fails if any sector fails; a sector with no 2-minute file is not a failure.

## `grid`

```
naturae grid --baseline <DAYS>
```

Prints the engine's trial periods, one per line, for a sector baseline (last minus first time of the cleaned curve) in days, using the default parameters. Used by the astropy reference script so both searches use the same grid.

## `validate`

```
naturae validate [--params <FILE>] <KIND> [OPTIONS]
```

`--params` is global to all `validate` kinds. Every kind that analyses stars downloads missing files into `<DIR>/<tic>/`, writes a JSON result file and prints the pass criteria with PASS or MISSED. A run completes whatever the counts are. In all of them `--jobs <N>` sets the number of parallel stars, trials or candidates (default half the cores, at least 1). Target lists are CSV files with `#` comment lines, a header line and rows ([`validation/targets/`](../validation/targets/)).

### `validate planets`

```
naturae validate planets --targets <CSV> --dir <DIR> --out <JSON> [--jobs <N>]
```

Known planets. List columns: `tic,sector,period_days,depth_ppm,tmag`. Each star's listed sector is analysed. A planet is recovered if the periodic signal has a period within 1 % of the catalogue period. "Flagged as a likely binary" means any of `OddEvenMismatch`, `SecondaryEclipse`, `VShaped`, `TooDeep` and, since engine 0.5, `PhaseLocked`; the same set is used by `binaries`, `field` and `inject`. Each record carries the engine's signal with all its fields. Criteria printed: planets recovered (at least 85), recovered planets flagged as likely binaries (at most 10 %) and, since engine 0.4, planets with a periodic-variable label instead of a recovered signal (at most 3 per 100 listed, and at most 3).

### `validate binaries`

```
naturae validate binaries --targets <CSV> --dir <DIR> --out <JSON> [--jobs <N>]
```

Known eclipsing binaries. List columns: `tic,sector,period_days`. Since engine 0.4 the criterion is "identified as a non-planet at the catalogue period": a binary-flagged signal or a periodic-variable label at the catalogue period or half of it (within 1 %), at least 40. The old count, "recognised" (a binary-flagged signal at the period or half of it), is printed and recorded as information. Since engine 0.5 the summary also records, as information, the binaries identified only through the new rules: `identified_only_by_secondary_anywhere` (the signal would carry no binary flag without the `secondary_anywhere` rule: its only binary flag is `SecondaryEclipse` and the half-phase `secondary_snr` is not above `secondary_snr_max`), `identified_only_by_phase_locked` (its only binary flag is `PhaseLocked`) and `identified_only_by_0_5_rules` (no binary flag without both rules).

### `validate field`

```
naturae validate field --sector <N> --count <N> --dir <DIR> --out <JSON> \
    --targets-out <CSV> --quiet-out <CSV> [--jobs <N>]
```

Unfiltered bright stars. The candidates are the TIC ids with a 2-minute light curve in the sector, in bucket listing order. A candidate is rejected if it is in the NASA Exoplanet Archive TOI table (fetched when the command runs) or its `TESSMAG` is missing or above 10. There is no filter on the engine's result. The run stops at the `--count`-th analysed star.

| Option | Meaning |
| --- | --- |
| `--sector` | Sector whose listing gives the candidates. |
| `--count` | Number of stars to analyse. |
| `--out` | JSON with every examined candidate, the summary and the criteria. |
| `--targets-out` | The analysed stars as `tic,sector,tmag`. |
| `--quiet-out` | The first 20 analysed stars with no periodic signal, no dip, no periodic-variable label (engine 0.4) and a sector noise factor of 2 or less, in the format `inject --targets` reads. |

Criteria printed, per 100 stars: periodic signals (at most 15), periodic signals without a binary flag (at most 5), dips not matching a periodic signal (at most 25). Since engine 0.4 the number of stars with a periodic-variable label is printed as information; labels are not periodic signals and do not enter the criteria.

### `validate quiet`

```
naturae validate quiet --dir <DIR> --out <CSV> --candidates <JSON> [--jobs <N>]
```

The first way of building quiet stars: sectors 1 and 2, filtered by what the engine reports. Superseded by `validate field`; kept for the version 0.1 validation. Since engine 0.4 it applies the same quiet-star rule as `validate field` (no signal, no dip, no variable label, sector noise factor 2 or less), so it no longer reproduces the 0.1 list. `--out` is the list (`tic,sector,tmag`); `--candidates` is a JSON file with every examined candidate.

### `validate inject`

```
naturae validate inject --targets <CSV> --dir <DIR> --seed <N> --out <JSON> \
    [--selection <JSON>] [--jobs <N>]
```

Injects transits into the raw flux of quiet stars and measures how many the engine recovers.

| Option | Meaning |
| --- | --- |
| `--targets` | Quiet-star list, `tic,sector,tmag` (from `validate field --quiet-out`, or the older `validate quiet`). |
| `--seed` | Seed for injection phases and dip times. The reports use 1. |
| `--selection` | The JSON of `validate field` (or `quiet`); copied into the output as provenance. |

The injection grid is fixed in the code: periodic depths 200, 500, 1000, 2000, 5000 ppm times periods 1, 3, 7, 12 d, and single dips of 1000, 2000 and 5000 ppm lasting 4 h. Criteria printed: periodic recovery (pooled, depth 1000 ppm or more and period 7 d or less, at least 90 %), recovered injections flagged as binaries (at most 5 %), single-dip recovery (depth 2000 ppm or more, at least 80 %), single dips that become a periodic signal (at most 5 %). Method details are in [validation](validation.md).

## Volunteer commands

These commands lend your computer to naturae.wiki, which gives out stars, compares the reports of several volunteers and keeps the result. This is a closed test. **Campaigns are experimental unless the verifier makes one public on purpose. In both, a signal in a report is not a planet.** The steps for a volunteer are in [volunteer quick start](volunteer-quickstart.md); the steps for the site owner and the verifier are in [compute runbook](compute-runbook.md).

### The connection: `--verifier` and `--token-file`

A computer holds one token for the volunteer connection and, if it is a verifier, one for the verifier connection. `link`, `unlink`, `status` and `work` take these two options:

| Option | Meaning |
| --- | --- |
| `--verifier` | Use the verifier connection instead of the volunteer one. |
| `--token-file <FILE>` | Keep the token in this file (created private, mode 0600) instead of the OS keychain, for computers that have none. One file per connection. Also read from the environment variable `NATURAE_TOKEN_FILE`. |

Where things are kept:

- **The token**: the OS keychain, or the `--token-file`. A build made with `--no-default-features` (the Linux release archives are) has no keychain; there a token file is always used: the one named, or else `token` (`verifier-token` for the verifier connection) in the program's data folder, beside `work`. The first line of a token file names the connection (`volunteer` or `verifier`) and the second holds the token. Asking a file for the other connection is an error. On Unix the file is refused if it belongs to another user, if group or others can read it, or if it is a link.
- **The work in progress** (downloads not yet searched, finished results not yet sent, `state.json`): a private folder, `work` for a volunteer and `verify` for the verifier, under the program's data folder. `--state-dir` names another folder.
  - macOS: `~/Library/Application Support/wiki.Naturae.naturae-transits/`
  - Linux: `~/.local/share/naturae-transits/`
  - Windows: `%LOCALAPPDATA%\Naturae\naturae-transits\data\`

  On Unix its folders are mode 0700 and its files 0600. Downloads are deleted once the star is searched, results once the site has them.

### `link`

```
naturae link [--verifier] [--token-file <FILE>] [--name <NAME>] [--no-browser]
```

Prints a short code and opens `https://naturae.wiki/link` in your browser. Sign in there, check the code and confirm. The computer then shows on your account page, and the token the site gives it is kept as described above.

| Option | Meaning |
| --- | --- |
| `--verifier` | Link as the verifier connection. The site lets only an account on its verifier list approve it. |
| `--token-file <FILE>` | See above. |
| `--name <NAME>` | The name this computer shows on your account; default is its host name. |
| `--no-browser` | Print the address instead of opening a browser. |

### `unlink`

```
naturae unlink [--verifier] [--token-file <FILE>] [--local] [--state-dir <DIR>]
```

Tells the site to forget this computer (the site gives back any star it held) and deletes the token here. You can also remove the computer from your account page at any time. Results not sent by then are not sent with another link; `unlink` says where they are.

| Option | Meaning |
| --- | --- |
| `--verifier`, `--token-file` | See above. |
| `--local` | Delete the token on this computer only, without telling the site: the computer stays listed on your account page until you remove it there. |
| `--state-dir <DIR>` | The folder `work` keeps its work in, if it is not the program's data folder (as `work --state-dir`): to say what is still waiting there. |

### `status`

```
naturae status [--verifier] [--token-file <FILE>] [--state-dir <DIR>]
```

Shows this computer and what it has sent: the account, stars analysed, results waiting for comparison, agreed and outvoted, signals found (experimental: not candidates) and the campaigns. It also says how many results are still waiting to be sent from this computer. `--state-dir` is the same as for `unlink`. The computer must be linked.

### `work`

```
naturae work [OPTIONS]
```

Asks the site for a star, downloads that star's public 2-minute light curves from the TESS bucket, searches them with the engine and sends the report back. It repeats until you stop it, or until a limit below is reached. The computer must be linked.

| Option | Meaning |
| --- | --- |
| `--verifier`, `--token-file` | See above. |
| `--jobs <N>` | Stars searched at the same time. Default 1; at most half the cores, so the computer stays usable (and at most 16). A larger number is refused. |
| `--max-mbps <X>` | Cap the download rate, in megabits per second. Default 20; the least allowed is 0.1. |
| `--once` | Stop after the first result is sent. If the site has no star right now, it waits for one. |
| `--max-tasks <N>` | Stop after N results are sent. N must be at least 1. |
| `--no-wait` | End (exit code 0) when the site has no star to give right now, or has computing switched off, instead of waiting. The work in hand is finished and sent first. |
| `--state-dir <DIR>` | Keep the work in progress in this folder instead of the program's data folder. |

When the site has computing switched off, `work` says so, checks again after a wait that grows to up to an hour, and goes on by itself. With `--once`, `--max-tasks` or `--no-wait` it ends instead (exit code 0), keeping its work.

Stop with Ctrl-C. It finishes the step it is in and saves; a second Ctrl-C stops at once. Nothing is lost: the next `work` goes on from where it was. When it ends it prints a line (`done`, `stopped`, `stopped (computing is off)` or `done (no star to search right now)`) with the numbers sent, given back and dropped, and a line on the results still waiting to be sent.

What it downloads: only the 2-minute light-curve files of the star it was given, from the public bucket, never from an address the site names. What it sends to the site: the engine's report of the star, its checksum, the name, checksum and size of each file it read, how long the search took, and the program version, engine version and platform. No file from your disk, no path, no user name.

### `campaign`

```
naturae campaign <build|upload|pause|resume|close>
```

For the verifier. `upload`, `pause`, `resume` and `close` use the verifier connection by themselves (they have no `--verifier`) and need a computer linked with `link --verifier`. `build` needs no link. A campaign is a list of stars and the engine version and parameters to search them with. A campaign is experimental unless you say otherwise twice: `build` writes `"experimental": true` without `--public`, and `upload` refuses a file that is not experimental without `--confirm-public`.

**`campaign build`**

```
naturae campaign build --name <NAME> --title <TITLE> --targets <CSV> --out <FILE> \
    [--all-sectors --max-sector <N>] [--copies <N>] [--verify-permille <N>] \
    [--deadline-hours <N>] [--priority <N>] [--public]
```

| Option | Meaning |
| --- | --- |
| `--name <NAME>` | Campaign name: lower-case letters, digits and dashes. |
| `--title <TITLE>` | Title shown to volunteers. |
| `--targets <CSV>` | Star list: `tic,sector,...` (extra columns are ignored). |
| `--all-sectors` | Search every sector up to `--max-sector` for light curves instead of using the sector of each line (one bucket listing per star and sector). Needs `--max-sector`. |
| `--max-sector <N>` | Highest sector to probe with `--all-sectors`. Needs `--all-sectors`. |
| `--copies <N>` | Copies of each star that must agree, 1 to 3. Default 2. |
| `--verify-permille <N>` | Share of agreed stars sent to a trusted verifier anyway, per thousand, 0 to 1000. Default 100. |
| `--deadline-hours <N>` | Hours a volunteer has to return a copy, 1 to 336. Default 48. |
| `--priority <N>` | Campaigns with a higher number are served first. Default 0. |
| `--public` | Write a public campaign (`"experimental": false`) instead of an experimental one. |
| `--out <FILE>` | The campaign file to write. |

**`campaign upload <FILE> [--confirm-public]`** sends a campaign file written by `build` to the site. A file that is not experimental is sent only when both are true:

- its engine is the engine of this program (`transit-core 0.5.0` today);
- you pass `--confirm-public`.

Otherwise nothing is sent and the program says which one is missing. The option changes nothing for an experimental file: it stays experimental. The program does not know whether its engine passed the validation; read [validation](validation.md) first. The site decides too: it refuses a public campaign whose engine is not on its cleared list.

**`campaign pause <NAME>`** stops handing out the stars of a campaign, for now. **`campaign resume <NAME>`** hands out the stars of a paused campaign again. **`campaign close <NAME>`** closes a campaign for good: the program has no command to open it again.

`upload`, `pause`, `resume` and `close` take `--token-file <FILE>` (keep the token in this file instead of the OS keychain).

### Exit codes

| Code | Meaning |
| --- | --- |
| 0 | Done. This includes `work --no-wait` with no star to search, and `work` ended by a limit. |
| 1 | An error. The program prints it in plain words on standard error. |
| 2 | The command line could not be read (a wrong or missing option). |
| 3 | The site needs another version of the program: update it (pull and build again). |

## Tests that are not commands

The agreement with astropy is a test, not a command; see [validation](validation.md) for how to run it.

## `service`

```
naturae service install [--jobs <N>] [--max-mbps <X>] [--token-file <FILE>] [--state-dir <DIR>]
naturae service show    [same options]
naturae service uninstall
```

Runs `naturae work` in the background at every start, with the options given (paths made absolute). `install` writes the file and prints the commands that start it; nothing is started by itself, and nothing runs as root. `show` prints the file without writing it.

- **Linux**: a systemd user unit, `~/.config/systemd/user/naturae.service`. Start it with `systemctl --user daemon-reload && systemctl --user enable --now naturae`; on a server, `loginctl enable-linger $USER` keeps it running while you are logged out. Output: `journalctl --user -u naturae`.
- **macOS**: a launchd agent, `~/Library/LaunchAgents/wiki.naturae.work.plist`, started with `launchctl bootstrap gui/$(id -u) <file>`. Output: `~/Library/Logs/naturae.log`.
- **Windows**: no file; `install` prints the PowerShell commands that register a Task Scheduler task `Naturae` at logon.

The service runs the program file that wrote it at the lowest priority (nice 19, idle I/O) and restarts it two minutes after a failure, but not after exit code 3 (the site needs a newer program). Stopping it sends SIGTERM: `work` finishes its current step, keeps its state and stops. After moving or updating the program file, run `install` again.

## The wiki: `search`, `read`, `subjects`, `popular`

```
naturae search <WORDS>... [--limit <N>]
naturae read <PAGE> [--links] [--no-pager]
naturae subjects [<SUBJECT>]
naturae popular [--subject <SUBJECT>]
```

They read `https://naturae.wiki/` with the desktop app's reading client (crate `naturae-wiki`): the same rules on request rate and sizes, and the `User-Agent` `Naturae-cli/<version>`. Opening a page with `read` may count as a reading of it on the site, as on the website.

| Command | Output |
| --- | --- |
| `search` | Matching pages, best first: title, id, review status and summary. `--limit` at most 20 (the site's cap), default 10. |
| `read` | The page as wrapped text: title, where it sits, review status, reading time, address, summary, body, then "Read first" and "Leads to". `<PAGE>` is a page id as `search` prints it, or the page's address (`https://naturae.wiki/...`). |
| `subjects` | Every subject with its slug and number of pages; with a slug, its areas and pages. |
| `popular` | The most read pages of the last 30 days, with their reads; `--subject` limits them to one subject. |

Drawing a page: formulas are shown as their TeX source, inline as `$...$` and display formulas on an indented line of their own (the wiki's macros, such as `\dd`, are left as written); figures as `[caption] address` (nothing is downloaded); tables as columns, or as `column: value` lines when too wide; a part the reader does not know as `[This part is only on the website.]`. `--links` numbers the links in the text and lists their addresses at the end (links to pages not written yet are not listed).

All four take `--width <N>` (default: the terminal's width, at most 100; 80 when the output is not a terminal) and `--plain` (no colour or bold; also when `NO_COLOR` is set or the output is not a terminal). `read` and `subjects` open the text in a pager when the output is a terminal: `NATURAE_PAGER`, else `PAGER`, else `less -FRX`; `read --no-pager` prints it instead.

# Volunteer quick start

`naturae` lends your computer to naturae.wiki: it takes a star,
downloads that star's public TESS light curves, searches them for transits
(the small, regular dips a planet makes when it passes in front of its star)
and sends the report back. Several volunteers search each star; the site
compares their reports.

## This is an experiment

- **The results are not discoveries.** A signal in a report is not a
  planet, and nobody will call it one on the strength of this program.
  The test campaigns were marked experimental; the public campaigns, from
  `tess-s80-bright-1` on, are not, and every signal in them goes to a person.
- **The engine is under validation.** Engine 0.5 passed all of its
  pre-registered criteria on data it had never seen, on 2026-12-10. That
  test has limits, listed in `validation/REPORT.md` (section "Limits"):
  lower sensitivity on noisier stars, some eclipsing binaries that still
  look like planets, little evidence for periods beyond 12 days,
  instrumental artefacts that get through, and identical results checked
  on Apple silicon and on x86_64 under emulation only, not yet on real
  Linux or Windows machines.
- The test is about the system: whether the program runs well on your
  computer, whether copies of one star agree, what breaks. Nothing is
  promised about credit, names or discoveries.

## Install

The desktop app is on the [releases page](https://github.com/Naturae-wiki/naturae-downloads/releases/latest): the `.dmg` for macOS (Apple silicon and Intel), the `windows` `.zip`, the `linux` `.tar.gz`.

The command line, on Linux and macOS:

```sh
curl -fsSL https://github.com/Naturae-wiki/naturae-downloads/releases/latest/download/install.sh | sh
```

It puts `naturae` in `~/.local/bin`. On Windows, download the `.zip` from
the releases page of the command line (the newest `cli-v*`).

### Programs that are not signed yet

The macOS and Windows programs carry no developer signature yet, so the
system warns before their first start. First check the download: its
SHA-256 must be the one on its line in `SHA256SUMS`, on the same page
(`shasum -a 256 FILE` on macOS, `sha256sum FILE` on Linux,
`Get-FileHash FILE` in PowerShell). A file that does not match is not ours.
Then:

- **macOS, the app** (`.dmg`): drag Naturae to Applications and open it.
  macOS says "“Naturae” Not Opened. Apple could not verify “Naturae” is
  free of malware that may harm your Mac or compromise your privacy."
  Choose **Done**, not "Move to Trash". Then open System Settings → Privacy
  & Security, choose "Open Anyway" next to Naturae, and confirm with your
  password; macOS asks once. Or, in
  Terminal: `xattr -d com.apple.quarantine /Applications/Naturae.app`.
- **macOS, the command line**: `install.sh` needs nothing more. A `naturae`
  downloaded with a browser: `xattr -d com.apple.quarantine naturae` once.
- **Windows**: when SmartScreen says it protected your PC, choose "More
  info", then "Run anyway". It asks once for each program. On Windows 11,
  **Smart App Control**, where it is on, can block an unsigned program with
  no "Run anyway". Do not turn it off for this: use the command line inside
  WSL (the Linux one), or wait for the signed programs.
- **Linux**: no warning.

From source, with Git and a recent stable Rust toolchain
(<https://rustup.rs>):

```sh
git clone <the address you were given> naturae-transits
cd naturae-transits
cargo build --release -p naturae-transits
```

The program is `target/release/naturae` (`.exe` on Windows).

## Connect this computer: `link`

```sh
naturae link
```

It prints a short code and opens `https://naturae.wiki/link` in your
browser. Sign in there, check the code, confirm. The computer then shows on
your account page under its host name (choose another with
`--name "My laptop"`; `--no-browser` only prints the address). The token
the site gives it is kept in your system's keychain.

## Work: `work`

```sh
naturae work
```

It runs until you stop it. Useful options:

| Option | Meaning |
| --- | --- |
| `--jobs N` | Stars searched at the same time. Default 1; at most half your cores, so the computer stays usable. |
| `--max-mbps X` | Cap downloads at X megabits per second. Default 20. |
| `--once` | Stop after one result is sent. If the site has no star right now, it waits for one. |
| `--max-tasks N` | Stop after N results are sent. |
| `--no-wait` | When the site has no star to give (or computing is switched off), finish and send what is in hand, then end instead of waiting. With `--once` it makes a quick try for scripts: one star if there is one, otherwise exit at once (exit code 0 either way). |
| `--state-dir DIR` | Keep the work in DIR instead of the default folder (below). |

When computing is switched off on the site (maintenance, a pause in the
test), `work` says "Computing is paused on naturae.wiki; waiting", checks
again every few minutes up to once an hour, and goes on by itself. With
`--once`, `--max-tasks` or `--no-wait` it ends instead, keeping its work.

When it stops it prints what this run did: stars analysed, results sent,
and results still waiting to be sent (they go out at the next start).

## What it downloads, what it sends

**Downloads**: only the public TESS 2-minute light-curve files of the star
it was given, from the public bucket of the Mikulski Archive for Space
Telescopes, `https://stpubdata.s3.amazonaws.com/` (about 2 MB per sector;
a star has one or a few sectors). Nothing else, and never from an address
the site names.

**Sends to naturae.wiki**: the engine's report of the star (the signals it
found, the numbers behind them), its checksum, the name, checksum and size
of each file it read, how long the search took, and the program's version,
engine version and platform (for example `macos-aarch64`). When linking:
the computer's name. No file from your disk, no path, no user name.

## Where it keeps files

- The token: the system keychain (or the `--token-file`, below). Where the
  keychain cannot be used, `token` in the program's data folder, created private.
- The work in progress (downloads not yet searched, finished results not
  yet sent, `state.json`): a private folder,
  - macOS: `~/Library/Application Support/wiki.Naturae.naturae-transits/work`
  - Linux: `~/.local/share/naturae-transits/work`
  - Windows: `%LOCALAPPDATA%\Naturae\naturae-transits\data\work`

  Downloads are deleted once the star is searched, results once the site
  has them.

## Stop

Press Ctrl-C. It finishes the step it is in (a search in progress can
take up to a few minutes; press Ctrl-C again to stop at once) and saves.
Nothing is lost either way: the next `work` goes on from where it was,
without downloading or searching again what is already done. On macOS and
Linux a search you stop this way is not counted as a failed try. On
Windows Ctrl-C stops at once and the search is counted: a star whose
search is cut short twice is given back as a file that could not be read. A star you
hold and never finish goes to another volunteer after its deadline
(usually two days).

## See what it did: `status`

```sh
naturae status
```

The computer, the account, stars analysed, results waiting for comparison,
agreed and outvoted, signals found (experimental: not candidates), and the
campaigns. It also says how many results are still waiting to be sent from
this computer (`--state-dir DIR` if you used one with `work`).

## Disconnect: `unlink`

```sh
naturae unlink
```

The site forgets the computer, gives back any star it held, and the token
is deleted. `--local` deletes the token here only, without asking the site
(the computer then stays on your account page until you remove it there).
Results not sent by then are not sent with another link; `unlink` says
where they are (`--state-dir DIR` if you used one with `work`). You can
also remove the computer from your account page at any time.

## A Linux machine without a desktop

A headless machine has no keychain to talk to. Without `--token-file` the
token goes to `token` in the program's data folder; to choose the file,
name the same one every time:

```sh
naturae link --no-browser --token-file ~/.config/naturae-token
naturae work --token-file ~/.config/naturae-token --jobs 2
naturae status --token-file ~/.config/naturae-token
```

The file is created private (mode 0600) and refused if others can read it.
Open the address `link` prints on any other device to confirm.

The default build links the system's D-Bus library for the keychain. On a
machine without it, build without the keychain (the Linux release archives
are built so); the token is then always kept in a file: the one named, or
`token` in the program's data folder:

```sh
cargo build --release -p naturae-transits --no-default-features
```

## Keep it running: `service`

```sh
naturae service install --jobs 2
```

writes a systemd user unit (Linux) or a launchd agent (macOS) that runs
`naturae work` at every start, and prints the one command that starts it.
On Windows it prints the Task Scheduler commands instead. See
[the command-line reference](cli.md#service).

## Something wrong?

Exit code 3 means the program is too old for the site: update it (pull and
build again). Anything else it cannot handle, it says in plain words; tell
the organisers of the test what it printed.

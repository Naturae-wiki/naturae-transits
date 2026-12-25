# The desktop app

`crates/naturae-app` is the volunteer program in a window: the same work loop as `naturae work`, drawn with iced. This page says how to run it, how to try it against a test site, how to build and package it on a Mac, where it keeps its files and how to remove all of it. Paths are relative to the repository.

Nothing here is published. There is no download, no notarised build and no update channel; the packages below are for this computer.

## Two builds

| Build | How | What it talks to |
| --- | --- | --- |
| The app | `cargo build --release -p naturae-app` | naturae.wiki, the public TESS bucket and this computer's keychain item (the command line's own). It has no option to name another site. |
| The demo build | the same with `--features e2e` | Only a site and a bucket on this computer: `--server`, `--bucket`, `--token-file` and `--state-dir` are all required and must be loopback addresses and plain files. Its window says "test site". It never opens the keychain. |

Starting the first one is real use: it reads the keychain and asks naturae.wiki for work. To look at the app without that, use the demo.

## Run

```sh
cargo run --release -p naturae-app                 # the app
cargo run --release -p naturae-app -- --theme day  # in the day theme
```

Pictures of single screens, with no network and no window left open, come from recorded states: `naturae-app --screenshot OUT.png --fixture STATE` (the states are named in `crates/naturae-app/src/fixtures.rs`; the options are at the top of `crates/naturae-app/src/main.rs`). With `--headless` no window is made at all and the picture is the same every time: it is what the golden tests compare (below).

## Demo

```sh
tools/e2e/app-demo.sh <site-checkout>
```

It builds the demo build in `target/demo`, starts the real site on a throwaway database with a fake bucket, links a computer and opens the app against it; quitting the app (from its menu-bar icon, or Cmd-Q) ends it and drops everything. It needs a local Postgres. `tools/e2e/README.md` has the details, and `E2E_DEMO_APP=<program>` runs another program (a packaged demo build, for one) in place of the one it builds.

## In the menu bar

While it works the app lives behind an icon in the menu bar (the tray on Windows and Linux). Closing the window leaves the work going; the first time, a panel comes down from the icon and says so. A click on the icon opens that panel (the state, the star in hand or the last one, three counts, Pause or Resume, "Open window", Quit); a right click opens a menu with the same choices. The icon pulses slowly while a star is being searched, is still otherwise, and carries a dot when an update is needed or the site no longer knows this computer. On macOS the Dock icon is there while the window is open.

Quit is in the panel, in the icon's menu and under Cmd-Q. Every way out, SIGTERM and the end of the session included, asks the work to stop as Pause does, waits two seconds for it and then for the settings being written: a star under analysis is kept and done again at the next start.

One app works in one app folder. It holds `instance.lock` there and listens on `instance.sock` (this user only); a second launch says `show` on it, which opens the first one's window, and exits. The socket takes no other word.

Not yet checked by a person, or not at all: a real click on the icon (the panel taking the keyboard and closing when it loses it), the look of the icon in a light and a dark menu bar, the app launched a second time from Finder as a bundle. The Windows and Linux halves (tray, named pipe, KSNI, the question asked where no tray exists) were written without those systems and have never been compiled or run. `crates/naturae-app/src/tray.rs` records where the icon is made in iced's start-up and why.

## Keyboard

iced 0.14 has no order of focus across buttons and no accessibility tree, so the app has its own keys and its own ring, and a screen reader cannot read the window (the icon's native menu, the window's title and the command line are what it can read).

- Cmd/Ctrl-1 to 4: Now, My stars, Signals, This computer. Cmd/Ctrl-comma: This computer. Cmd/Ctrl-[ and ]: back and forward among the Read screens.
- Space: Pause or Resume (on the computing screens and in the panel, not while a field is typed in or a page is read). Esc: closes the panel.
- Tab and Shift-Tab move a blue ring, Enter presses what it is on. The ring reaches every button, row and chip of the window and of the panel: the side bar, the contents of a page, Save, Copy link and Open in browser, the lists of Read, the stars and signals, the choices of This computer. When it goes to something out of sight, the list scrolls to it (`keys::bring_into_view`).
- The up and down arrows, Page Up, Page Down, Home and End scroll the screen or the page being read.
- Not reachable by keyboard yet: the links inside the text of a page. A new button must be drawn through `keys::focusable`, or it is not reachable either.

"This computer" has a choice and two switches under Appearance: how the Now screen looks (Full, or Simple: the same data in sentences, `screens/simple.rs`; Full until the person changes it), Larger text (everything a quarter larger) and Reduce motion (the mark stops moving and only grows dimmer and brighter; the system's own setting is followed too, read at start on macOS and GNOME, not on Windows).

## Saved pages

"Save" on a page of the wiki keeps it, with its figures, in `app/saved/`: one JSON file for each page, named by a digest of the page's id (`wiki/saved.rs`). Saving asks the site for nothing. A saved page opens from its file at once; the site is still asked, its answer takes the place of the copy, and when it does not answer the copy stays with a line that says so. At most 1,000 pages, 32 MB each. Papers cannot be saved: the site keeps those for signed-in readers, and the app has no sign-in for the wiki.

## Searches

The app does one search, dips in the light of stars from TESS. What it can do is a list with one entry; `docs/adding-a-search.md` says how to add another.

## Golden pictures

`crates/naturae-app/tests/screens.rs` draws each state with no window (`shot::render_fixture`: bundled fonts, the usual window size, the mark at a fixed time, the software renderer) in night and day and compares it, pixel for pixel, with the picture kept in `crates/naturae-app/tests/golden/` (computing) or `tests/goldens/wiki/` (reading). A picture that is not there fails the test. After a change that is meant to be seen, look at what the failing test wrote under `target/tmp`, then record: `NATURAE_UPDATE_GOLDEN=1 cargo test -p naturae-app --test screens`. The comparison is exact on macOS on Apple silicon only; elsewhere the tests check that each picture is drawn. Formulas make the reader's pictures depend on the version of the typesetter: an update of it re-records them in its own commit.

## Build and test

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p naturae-app
```

The tests use no network, no keychain and no window.

## Package (macOS)

```sh
cargo install cargo-packager --locked --version 0.11.8   # once
tools/package/macos.sh               # target/package/plain/bundle/, for this Mac's processor
tools/package/macos.sh --universal   # the same, for Apple silicon and Intel: the published one
tools/package/macos.sh --test-site   # target/package/test-site/bundle/
```

The script redraws the icon, builds the release program in a target folder of its own, lets cargo-packager assemble the `.app` from `crates/naturae-app/Packager.toml`, signs it ad hoc, checks the signature and packs a `.dmg`. It prints the two paths. It starts nothing and installs nothing, and `target/` is not tracked by git.

| | The app | The demo build |
| --- | --- | --- |
| Bundle | `Naturae.app` | `Naturae (test site).app` |
| Identifier | `wiki.naturae.desktop` | `wiki.naturae.desktop.e2e` |
| Disk image | `Naturae-<version>-universal.dmg` (published as `naturae-transits-macos-universal.dmg`); `-arm64` without `--universal` | `Naturae-test-site-<version>-arm64.dmg` |

What is in the bundle: the program (`Contents/MacOS/naturae-app`; fonts and the brand mark are inside it), the icon, and `Contents/Resources/licenses/` with the project's licence, the licence of each font (Newsreader, Hanken Grotesk, JetBrains Mono, STIX Two Math) `THIRD-PARTY-CRATES.txt`, the name, version and licence of every Rust library built in, and `THIRD-PARTY-LICENSES.txt`, their texts (`tools/package/licences.py`).

Things to know:

- **The signature is ad hoc** (`codesign -s -`). It carries no identity. The bundle opens without a word on the Mac that built it; one that was downloaded is stopped by Gatekeeper the first time. Tried on 2026-12-25 on macOS 27.3 with the published 0.1.0 `.dmg`, marked as a browser download: "“Naturae” Not Opened. Apple could not verify “Naturae” is free of malware that may harm your Mac or compromise your privacy.", with the buttons Move to Trash and Done. It is not the "is damaged" message, which has no way past it. The way past this one is System Settings → Privacy & Security → Open Anyway, which asks for the password (that last step was not tried). `docs/volunteer-quickstart.md` tells volunteers so. A Developer ID signature and notarisation wait for the owner (plan, D11).
- **The published build is universal**, one program for Apple silicon and Intel (`--universal`). Without that option it is built only for the kind of Mac it is built on. The minimum system is macOS 11.
- **The name, identifier and version** in `Packager.toml` are checked against the program's own constants by `crates/naturae-app/tests/packaging.rs`. The identifier does not follow the name: macOS ties the keychain's permission and login items to it.
- **Two steps are the script's, not cargo-packager's.** Its signing step always asks Apple's timestamp server, and its `.dmg` step arranges the window by scripting Finder; the script signs with `codesign` and packs with `hdiutil` instead, so the disk image has the app and a link to Applications but no arranged background.
- **The program should not name this computer's folders.** The script replaces the home folder and the checkout in every path the compiler records. Two paths are still inside: `crates/naturae-app/src/fixtures.rs` compiles in where the checkout's light-curve fixture is (for `--screenshot`), which also means that option only works where the program was built.
- **Some Rust libraries carry no licence file in their package.** `THIRD-PARTY-LICENSES.txt` then has the common text of the licence they name, with their authors, and says so.

To check a package without starting it:

```sh
codesign --verify --deep --strict --verbose=2 target/package/plain/bundle/Naturae.app
plutil -lint target/package/plain/bundle/Naturae.app/Contents/Info.plist
otool -L target/package/plain/bundle/Naturae.app/Contents/MacOS/naturae-app
hdiutil attach -readonly -nobrowse target/package/plain/bundle/Naturae-0.1.0-arm64.dmg   # then look, then: hdiutil detach <mount point>
```

### The icon

`tools/package/icon.sh` draws it from the brand mark (`crates/naturae-app/assets/mark.svg`, the site's small symbol) with `crates/naturae-app/examples/icon.rs`: the mark at rest, in the night theme's colours, on a rounded square of the night background. It writes `crates/naturae-app/assets/icon/` (`icon.icns`, `icon-1024.png`, and the menu-bar template images `tray-template.png` and `tray-template@2x.png`) and the sheet `docs/design/prototype/icon/preview.png`. Those files are tracked; run the script again after the mark changes and commit the result. The program carries `tray-template@2x.png` and draws the menu-bar icon's states on it (`tray.rs`).

## Start at login

Off unless asked for: an unticked box at the end of the first run, and a switch under *This computer* → Work. The switch shows what the system says, read back each time.

- **macOS:** one file, `~/Library/LaunchAgents/wiki.naturae.desktop.plist` (keys `Label`, `ProgramArguments`, `RunAtLoad`, `ProcessType`). It names the program inside the bundle where it is when the switch is turned, with `--background`. launchd reads the folder at the next log in; `launchctl` is never called. Turning the switch off deletes the file. If the app is moved, its next start rewrites the file with the new place. An app that macOS runs from a moved copy (opened where it was downloaded) is not installed, and says to move it to Applications first. A signed build should move to `SMAppService`.
- **Linux:** `~/.config/autostart/wiki.naturae.desktop.desktop` (or under `$XDG_CONFIG_HOME`).
- **Windows:** a value `wiki.naturae.desktop` under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, never `HKLM`.

Started with `--background` the app opens no window, only its icon (and no Dock icon on macOS); where no icon can be shown the window opens. The demo build never installs itself: its box and its switch are still and say so.

Not yet checked by a person: logging out and in with the switch on, then off. The Linux and Windows halves were written without those systems; the Windows one has never been compiled or run, and the Linux one only as far as the file it writes (the tests write it on macOS).

## Where files go

On macOS, under `~/Library/Application Support/wiki.Naturae.naturae-transits/`:

| Folder | What | Whose |
| --- | --- | --- |
| `work/` | the star in hand, results not sent yet, downloaded light curves (deleted after each analysis) | shared with the command line; the app writes nothing of its own here |
| `app/` | `settings.json`, `history.jsonl`, `saved/` (the pages kept to read offline) | the app's |

The computer's token is in the keychain, service `wiki.naturae.compute`, shared with the command line. Where the keychain cannot be used (a Linux computer without a Secret Service), it is in `token` in the data folder, the command line's same file. The demo build keeps everything in the folders it is given and its token in a file.

## Remove everything

1. In the app, *This computer* → disconnect (or `naturae unlink`): the site forgets the computer and the token leaves the keychain. The account page of the site lists the computers and can remove one too.
2. Turn *Start at login* off (or delete `~/Library/LaunchAgents/wiki.naturae.desktop.plist`).
3. Quit the app and delete it (the `.app`, wherever it was put, and the `.dmg`).
4. Delete `~/Library/Application Support/wiki.Naturae.naturae-transits/`.
5. If step 1 was skipped, delete the item `wiki.naturae.compute` in Keychain Access.
6. For the build folders: `rm -rf target/package` (and `target/demo` for the demo). `cargo uninstall cargo-packager` removes the packager.

# Naturae, phase 3 addendum: the wiki in the desktop app — Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** The desktop app becomes "Naturae": the wiki and the computing in one window. A person can browse the subjects, the most read pages and search; read a page natively, formulas, figures and tables included, in both themes, offline once opened; see, beside the star the computer is searching, the wiki pages that explain what the program does; and, signed in, mark pages as read and keep saved papers. Finished when the owner can open the app against the local test site, read the three spike pages and the demo pages without a browser, find the same words, formulas and status labels as on the website, and sign in and out.

**Architecture:** A new library crate `naturae-wiki` (no iced) holds the API client, the disk cache, the HTML-to-blocks parser and the formula typesetter (mathra, TeX to SVG, in Rust). The app (`naturae-app`) gets a `wiki/` module with the reader widgets: the paragraph widget proven in the spike (`crates/wiki-spike/src/flow.rs`: words and formula SVGs on one baseline) and views for each block. The page API's HTML is parsed in the app; the TeX of every formula comes from KaTeX's `<annotation encoding="application/x-tex">`, so the app never runs KaTeX or JavaScript. Sign-in reuses the site's app sign-in (`/api/v1/app/*`) and keeps its session apart from the computing link token.

**Tech stack:** Rust 1.99, edition 2024. iced 0.14 (already used by the app; the reader needs the `advanced` and `svg` features). New: `mathra` 1.12 (TeX to SVG, MIT OR Apache-2.0, fonts OFL-1.1 / GUST), `html5gum` 0.9 (HTML tokenizer, MIT). Existing: `ureq` 3, `serde_json`, `keyring` 3, `directories` 6. No web view, no JavaScript engine.

**Specs:** the phase 3 plan (`2026-12-10-phase-3-desktop-app.md`, decisions D9, D15, D20, D22, the agents rules), the brand and site connection design (`docs/superpowers/specs/2026-12-09-brand-and-site-connection-design.md`), the spike crate `crates/wiki-spike` and its pictures in `docs/design/wiki-spike/`.

**Not in this phase:** editing or contributing to the wiki from the app; the paper reader (papers are links to arXiv and the site); comments, reviews, the reviewer role, academic ticks; any deploy of the site changes; any release.

## What was read, and what could not be verified

- This repository at `c3d1ac6` (the phase 3 work so far): `crates/naturae-app/src/{main.rs,app.rs,style.rs,view.rs,screens/*}`, `tools/e2e/{app-demo.sh,README.md}`, `crates/naturae-transits/tests/support/e2e_harness.rs` (the demo site uses the site's `tests/fixtures/good` content, 22 Markdown files).
- Site, read only, worktree `compute-phase-2`: `src/web/{reader_api.rs,api.rs,mod.rs,pages.rs}`, `src/views/mod.rs`, `src/accounts/{app.rs,web.rs}`, `templates/{entry.html,crumbs.html,signin_app.html}`, `assets/css/{style.css,pages.css}`. A copy was built and run on a loopback port against a `git archive` of the public content repository (`main`, 2026-12-07); every page JSON was fetched from that copy. Nothing was asked of naturae.wiki.
- The mobile app (Expo), read only: its page screen is a WebView with the site's stylesheets, a status banner, crumbs, a mark-read toggle and share; search is debounced at 250 ms with `limit=20`.
- iced 0.14 sources (`iced_widget` 0.14.2, `iced_core` 0.14.0, `iced_runtime` 0.14.0): `rich_text`, `text`, `table`, `scrollable`, `svg`, `widget::Operation`, `window::screenshot`.
- **Not verified:** whether winit 0.30 hands a running macOS app the `naturae://` URL it was opened with (Apple Event `kAEGetURL`); how cosmic-text draws an italic or bold that has no font file (the app bundles neither); screen-reader behaviour of anything in an iced window (none is expected, D20).

## What the spike found

All numbers are from the local copy of the site and the content of 2026-12-07. The code is `crates/wiki-spike`; the pictures are in `docs/design/wiki-spike/`.

**The content.** 421 pages, all `ai_draft`. 15,083 formulas (13,917 inline, 1,166 display), 9,892 distinct; KaTeX reports no error. About 65 KB of HTML per page, most of it KaTeX markup (27.6 MB in all). Tags: `p` 4,860, `h2` 1,723 (no `h3`), `strong` 1,573, `a` 1,098 (all links to wiki pages), `li` 670, `td` 540, `tr` 236, `ul` 201, `figure`/`img`/`figcaption` 130 (all SVG), `th` 116, `table` 41, `em` 33, `ol` 23, `blockquote` 3, inline `code` 1. None: `pre`, footnotes, `hr`, admonitions, external links, links to unwritten pages. Environments: `pmatrix` 64, `aligned` 6, `vmatrix` 4, `cases` 2. Wiki macros: `\unit` 1,224, `\dd` 744, `\vers` 132, `\uJ` 44, `\uI` 43, `\uK` 40. 167 distinct commands, most used `\vec` 2,709, `\,` 1,857, `\frac` 1,483.

**Formula options**, each run on all 9,892 distinct formulas (release build, Apple silicon, times per formula):

| Option | Rendered | Failures | Speed | Binary added | Licence | Look against KaTeX |
| --- | --- | --- | --- | --- | --- | --- |
| **mathra 1.12**, STIX Two | 9,892 (100 %) | none | median 22–25 µs, p99 ~105 µs; 0.31 s for all | ~3 MB (~4 MB with Latin Modern too) | MIT OR Apache-2.0; fonts OFL-1.1, Latin Modern GUST | structure right everywhere checked (cases with `\\[4pt]`, `\underbrace`, `vmatrix`, `\pmod`, `\widehat`); heavier strokes; 14 width outliers; one real bug: `v_1'` sets the prime before the subscript (51 distinct formulas, 53 uses) |
| mathra, Latin Modern | 9,892 (100 %) | none | 32 µs | | | nearly KaTeX's own look; thin strokes, faint at 1x on the night ground |
| latex-rust 3.0.3 | 9,885 (99.9 %) | 5 "script has no base", 2 `\pmod` | 36 µs | 2.8 MB | MIT / Apache-2.0 | `\\[4pt]` printed as text, `\vec` arrows misplaced, `vmatrix` misaligned; 221 width outliers |
| typst 0.15 + mitex 0.2.4 | 9,892 after 6 symbol renames and 2 file patches (93.2 % before) | none after patches | 0.82 ms | 49.9 MB (fonts included) | Apache-2.0; fonts GUST | closest to KaTeX's face, but inline matrices too small, `\\[4pt]` printed, `\|z\|` spacing wrong; breaks whenever Typst renames symbols |
| mathrax 0.1.1, TeX input | 8,359 (84.5 %) | unsupported commands (`\tfrac`, `\varphi`, `\rho`, …) | | | MIT | |
| mathrax, KaTeX's MathML | 9,854 (99.6 %) | 38 missing accent glyphs | 42 µs | 2.5 MB | | operator spacing lost ("sina") |
| iced_math 0.5 (pulldown-latex) | 9,816 (99.2 %) | 76 parse errors | 19 µs | small | MIT / Apache-2.0 | letters upright, spacing lost: not acceptable |
| mathjax-svg-rs 0.4 (boa) | 9,616 (97.2 %) | 276 "asynchronous action required" | median 4.8 ms | 10.8 MB | MIT, MathJax Apache-2.0 | the JS engine crashed 18 times in the run |
| The site serves SVG | — | — | — | 0 | — | the `katex` crate has no SVG output; the site would need mathra or Typst itself, and the pages would grow by about 56 MB of SVG (twice today's HTML). Not recommended. |

**The reader prototype** (`cargo run -p wiki-spike -- --page keplers-laws --theme day`, add `--screenshot out.png --scale 1|2 --height 1600 --anchor ID --math stix|lm`). Parse 0.5–2.2 ms and typeset 2.0–3.5 ms per page in a release build (29–74 distinct formulas). Side by side with Chrome (`reader-*.png`), the text, line height, link style, figures on their light panel, tables, lists, display formulas and the status line match closely at 1x and 2x, night and day. Works: headings, paragraphs with bold and links, inline and display formulas on the text's baseline, numbered and bulleted lists, figures with captions, tables, block quotes, code, links between pages, anchors (a custom `widget::Operation` finds the heading and `scroll_to` moves there), a click on a formula copies its TeX. Does not work or looks worse:

- No text selection: iced 0.14 cannot select static text (`text_editor` can, but holds no pictures).
- No screen reader (D20 of phase 3).
- A long inline formula never breaks across lines; KaTeX breaks after relations and operators. On a narrow window it overflows.
- No letter spacing in iced: the small upper-case labels are tighter than the site's.
- The app bundles no bold or italic cut of Hanken Grotesk: `<strong>` is set in Medium, `<em>` is untested.
- iced 0.14.2's `table` takes its line colour from the theme only; lines are drawn between rows, not under the last one.
- The site puts the contents list, the tags and "3 min read" above the text; the API sends no reading time and no tags.
- Latin Modern is faithful at 2x but faint at 1x on the night ground; STIX Two is legible everywhere and a little heavier than KaTeX.

## Global constraints

Those of the phase 3 plan hold, and:

- The site is read only, except the site tasks (W-S1, W-S2), which work in a **new** site worktree on a local branch, are never pushed and never deployed. The owner decides when they go live.
- No request to naturae.wiki from tests, scripts or agents. Every test of the wiki section runs on fixtures or against the demo world.
- The app identifies itself with one `User-Agent`, `Naturae-desktop/<version>`, which contains none of the site's crawler words (`bot`, `fetcher`, `preview`, `headless`, …) and no personal data.
- Words: status labels exactly as the site says them ("AI draft, not yet reviewed", "In review", "Reviewed by … on …"). Nothing in the wiki section says or suggests that a star, a signal or a page is a discovery.
- Wiki text and figures are CC BY-SA 4.0. Any copy of them in this repository (fixtures, demo content) carries the credit "Naturae, https://naturae.wiki, Naturae contributors, CC BY-SA 4.0" and says what was changed.

## What must not change

1. Everything in "What must not change" of the phase 3 plan (engine, protocol, command line, state folder, keychain service `wiki.naturae.compute`, tests).
2. The computing screens' behaviour: the wiki section adds screens and a top-level choice; it does not change what Now, My stars, Signals and This computer show.
3. The site's view counts: one person opening one page once is at most one view, as on the website; nothing the app does in the background counts as a view.

## Decisions

As in the phase 3 plan: options, the recommendation this plan follows, and why. **Owner** marks the ones only the owner can take.

**W1. How API HTML becomes native blocks.** *Options:* (a) parse the page API's HTML in the app; (b) the site adds a structured form (`format=blocks`, JSON blocks with TeX instead of KaTeX markup); (c) the app fetches the Markdown source. *Recommendation:* (a) now, (b) later as an optimisation. *Why:* the HTML comes from pulldown-cmark and uses a dozen tags; the spike parses all 421 pages with no unknown block and every formula found. (b) would cut each page from about 65 KB to about 10 KB and remove a parser, but it is a second contract to keep in step with the website; worth it once the reader is stable. (c) needs the wiki's Markdown extensions and link rewriting in the app: two renderers of one source. (Tasks W7, W-S1.)

**W2. Formulas.** *Options:* in the table above. *Recommendation:* mathra, typesetting the TeX from the annotation, in the app. *Why:* the only option with every formula right, 30 µs each, about 3 MB, permissive licences, pure Rust, no JavaScript. It also gives speech text (16 languages) and MathML for later accessibility work. The prime bug is reported upstream by the owner or worked around in the macro expansion (W8). (Tasks W8, W9.)

**W3. The math face. Owner.** *Options:* STIX Two (mathra's default); Latin Modern (KaTeX's look); STIX at 1x and Latin Modern at 2x. *Recommendation:* STIX Two everywhere. *Why:* legible on both grounds at 1x (`reader-math-night-1x-faces.png`); Latin Modern matches the website better at 2x (`reader-math-day-2x-latin-modern.png`) but is faint at 1x on the night ground, and mixing faces by screen makes the same page look different on two screens. One face also saves 1 MB.

**W4. Where the macros come from.** The page API sends TeX with the wiki's own macros (`\dd`, `\unit`, `\vers`, `\uI`, `\uJ`, `\uK`) unexpanded. *Options:* a copy of `katex-macros.json` in the app; the site sends them (`GET /api/v1/meta`). *Recommendation:* both: the app ships today's six and prefers the site's list when it has one. *Why:* a macro added to the wiki would otherwise show as an error in every installed app until an update. (Tasks W8, W-S1.)

**W5. Text selection.** iced 0.14 cannot select static text. *Options:* (a) none, with copy actions: a click on a formula copies its TeX, a "Copy" button copies the page's link, and "Copy text" copies the page as plain text with TeX; (b) a "Select" mode that shows a paragraph in a read-only `text_editor` (text and TeX, no pictures); (c) write selection into the paragraph widget. *Recommendation:* (a) in this phase; (c) later if people ask. *Why:* (b) changes what the person sees while they select; (c) is real work (hit testing inside shaped words, a selection model across blocks, the clipboard) for a reader whose pages are also one click away in a browser, where selection works. (Task W13.)

**W6. Accessibility of the reader.** No screen reader can read an iced window (phase 3 D20). *Recommendation:* every page has "Open on naturae.wiki" in the same place, with a keyboard shortcut (Cmd/Ctrl-Shift-O); the website is readable by screen readers (KaTeX includes MathML); the app has a text size setting (iced's scale factor for the reader); the download page says the reader is not screen-reader accessible. Keep mathra's speech text with each formula, ready for an accessibility tree. *Why:* the honest option without a forked toolkit. (Task W13.)

**W7. Status labels. Owner.** *Options:* (a) as on the website: the quiet meta line under the summary ("AI draft, not yet reviewed"); (b) as on the mobile app: a banner above the text. *Recommendation:* (a) on the page, plus the same words as a small tag in lists and search results, where the website shows none. *Why:* the task asks for "visible as on the site"; every page is an AI draft today, so a banner on every page would be noise; a tag in lists lets people choose reviewed pages once there are some. (Tasks W4, W10.)

**W8. Where the wiki pages are drawn.** The reading column is the website's: 756 points wide, 18-point text, line height 1.7. The contents list moves from the top of the page to the side bar (it is long on every page and the side bar has room). Tags and reading time appear once the API sends them (W-S1). (Task W10.)

**W9. Links.** A link to a wiki page opens in the app (history kept, Back and Forward with Cmd/Ctrl-[ and ]); `#id` scrolls; any other address opens in the browser only after the app shows its host; a link to an unwritten page (`class="missing"`, none today) is shown dashed and does nothing. Links in a page are never followed in the background. (Task W10.)

**W10. Offline reading and caching.** *Recommendation:* every page the person opens, with its figures, is kept on disk in the OS cache folder (`<cache>/naturae-transits/wiki/`, beside the phase 3 app folder rules of D9), up to 200 MB, least recently read first out. A page is shown from the disk at once and refreshed in the background when older than the API's `max-age` (60 s) and the network is there; a figure is kept 24 hours before it is asked again, as the site's `Cache-Control` says. "Save for offline" on a subject downloads its pages one per second (W11). Typeset formulas are not stored: typesetting a page takes about 3 ms. *Why:* the API's own cache headers; the disk folder is a cache, so the OS may clear it, and nothing in it is personal except which pages were read, which the person can clear in settings. (Task W11.)

**W11. Being a good client of the site, and visit counts.** The site counts a view per `GET /api/v1/pages/{id}`, once per reader (address and `User-Agent`) per page per UTC day, and ignores crawler `User-Agent`s. *Recommendation:* the app asks for a page only when the person opens it (no prefetch of links, of the next page or of search results); a background refresh of a page already on screen is the same reader on the same day, so it adds nothing; "Save for offline" sends `Sec-Purpose: prefetch` (the standard header browsers send for prefetches) and the site, on its branch, stops counting requests that carry it (W-S1); until then the app offers "Save for offline" only for pages already opened. At most 1 request a second in the background and 4 at once in the foreground; a `429` or `503` waits for `Retry-After`. *Why:* the counts are the wiki's "most read" list; an app that inflates them would change what everybody sees. (Tasks W1, W11, W-S1.)

**W12. The app's name and navigation. Owner.** The app is now "Naturae" (the phase 3 constant `PRODUCT_NAME`; D10 there proposed "Naturae Observatory" for a computing-only app). *Options:* (a) one window, a side bar with two groups, **Read** (Home, Search, Saved) and **Compute** (Now, My stars, Signals, This computer), the account at the bottom; (b) two windows; (c) tabs at the top. *Recommendation:* (a), and the product name "Naturae". The window opens on the last group used; on the first run, on Read if the computer is not linked and on Now if it is. The menu-bar or tray menu stays about the computing only. *Why:* one place, one side bar the app already has (249 points); the menu bar is for the background work, not for reading. If the owner keeps "Naturae Observatory" for the computing, it becomes the name of the Compute group.

**W13. Wiki pages beside the star in hand (stage 2).** *Recommendation:* under the Now screen's step strip, a quiet card "How this works" with at most three links, chosen by hand in the app (one file, `wiki/explain.rs`, a fixed list of page ids, each with one plain sentence of why it is there), never chosen from the star or the result. The list today: `astrophysics/observational-foundations/celestial-coordinates` (where the star is: right ascension and declination, shown with the TIC number), `mechanics/gravitation-and-central-forces/keplers-laws` (why a transit repeats with a period), `mechanics/gravitation-and-central-forces/reduced-mass`; when written, `astrophysics/planetary-systems-and-exoplanets/exoplanet-detection-methods` and `astrophysics/observational-foundations/magnitudes` take the first places. A page the site answers `404` for is left out. The card never sits inside the result card, never changes with the result, and its sentences describe the method, never this star ("Why a transit repeats", not "Your planet's orbit"). *Why:* the app must not suggest a discovery; a fixed, hand-written list cannot. (Task W6.)

**W14. Sign-in on the desktop. Owner (site change).** The site's browser flow for apps (`?app=<PKCE challenge>`) ends on "Continue in the Naturae app", a page with a button to `naturae://signin?code=…`, never a redirect (any app can claim a custom scheme). *Options:* (a) the same: register `naturae://` with the OS (macOS `CFBundleURLTypes`, Windows per-user registry, Linux `x-scheme-handler`) and catch the URL; (b) a loopback address (RFC 8252 §7.3): the app listens on `127.0.0.1:<random port>` for one request, and the site's last page has a button to `http://127.0.0.1:<port>/signin?code=…` (a site change: accept a loopback target with the challenge); (c) the last page shows the one-time code and the person pastes it into the app. *Recommendation:* (b), with (c) as the fallback when the listener cannot start. *Why:* (a) needs the custom-scheme URL delivered to a running iced app on three platforms; for macOS that is not verified in winit 0.30, and on the desktop any app can register the scheme too. (b) is the standard for desktop apps, needs no registration, and the code is still worth nothing without the PKCE verifier only the app holds. The site change is small and stays on a local branch (W-S2). (Tasks W14, W-S2.)

**W15. The account session and the computing link token.** *Recommendation:* keep them apart. The session (from `/api/v1/app/session`) goes into the keychain under a new service `wiki.naturae.account`, slot `session`; the computing token stays in `wiki.naturae.compute` and is never replaced by the session. *Why:* the computing token is scoped to claiming and reporting tasks for one computer, stored by the site as a hash, listed and revocable in `/api/v1/me/computers`, and held by a loop that runs unattended all day. The session is a bearer secret with full power over the account: export, delete, change the profile, sign out other devices. Giving the background loop the session would turn a leak of the work folder or a crash dump into a lost account; giving reads and papers the computing token would need the site to widen its scope. Kept apart, signing out of the wiki leaves the computer working, and unlinking the computer leaves the reader signed in. The app shows both on one Account screen and warns when they belong to different accounts. A later convenience, on the site's branch only if the owner wants it: a signed-in app approves its own computing link without typing the code (the device grant's approval with the bearer), still producing a separate scoped token. (Tasks W14, W15.)

**W16. What a signed-in reader gets (stage 4).** Mark as read and see it in lists (`PUT`/`DELETE /api/v1/me/reads/{id}`, `GET /api/v1/me/reads`), progress per subject (`GET /api/v1/me/progress`), saved papers (`GET /api/v1/me/papers`, `PUT`/`DELETE /api/v1/me/papers/{id}`), sign out (the session is deleted on the site and in the keychain). Nothing else of the account in this phase; "Manage your account" opens the website. *Why:* the mobile app's set; account changes are rare and safer in the browser. (Task W15.)

**W17. Formula errors.** A formula mathra cannot typeset is shown as its TeX in the code face and the error colour, as the website shows a KaTeX error, and counted in a debug log. Never hidden, never a blank. (Task W8.)

**W18. Screenshot goldens for the wiki.** As phase 3 D22: iced_test, exact on macOS Apple silicon, both themes, 1x and 2x, from fixture pages in this repository (the spike's three plus one with a quote, a `cases` formula and a wide display formula). Formulas make the pictures depend on mathra's version: a mathra update re-records goldens in its own commit, after a look. (Task W12.)

**W19. The demo world's wiki.** The demo site today serves the site's 22-file test fixture. *Recommendation:* `tools/e2e/wiki-demo/content/`, about 15 real pages with their figures copied from the public content repository (credited), chosen to cover every block kind and the W13 pages, plus three copies whose status is changed to `in-review` and `reviewed` (with a fictitious reviewer) so the labels can be seen; the demo script passes it to the site as `NATURAE_CONTENT_DIR`. *Why:* the owner's demo then shows the wiki section with real pages and every status, offline. (Task W2.)

**W20. Find in page.** *Recommendation:* Cmd/Ctrl-F searches the page's text (not inside formulas), highlights the block and scrolls to it. *Why:* without selection, find is the one way to locate a word; it costs a search over the parsed blocks and the anchor scroll the spike proved. (Task W13.)

## Review focus

1. No request the person did not cause, except the refresh of the page on screen; no prefetch; the `User-Agent` and request rate as in W11 (a test counts the requests of a scripted session against a local stub).
2. Sessions: the verifier never leaves the app; the loopback listener takes one request, from `127.0.0.1`, with the exact path and state, then closes; the session never appears in logs, errors, screenshots or the cache folder (W14, W15).
3. Status labels and the W13 card: words exactly as specified; no page link inside a result.
4. Every formula of the fixtures and the demo pages is typeset or shown as its TeX; none disappears.
5. The computing screens and the command line are unchanged (phase 3 "What must not change").

## Architecture in detail

### Crates after this addendum

- `naturae-wiki` (new, library, no iced): `api` (types for subjects, pages, popular, search, papers, me; ureq client with the rate rules of W11), `cache` (disk cache of W10), `blocks` (HTML to `Block`/`Inline`, from the spike's `blocks.rs`), `math` (mathra, macros, sizes in em: from the spike's `math.rs`, returning SVG bytes instead of an iced handle), `text` (plain text of blocks, for "Copy text" and find).
- `naturae-app`: `src/wiki/{mod.rs,flow.rs,page.rs,home.rs,search.rs,saved.rs,explain.rs,account.rs}`; `flow.rs` is the spike's widget; `style.rs` gains `figure_bg`, `code_bg`, `missing` and the three faces' metrics.
- `wiki-spike` stays as the record of the spike until Task W10 lands, then is deleted (its fixtures move to `naturae-wiki/tests/fixtures/`).

### Data flow

The person opens a page → `api::page(id)` (cache first, network refresh) → `blocks::parse(html)` (about 1 ms) → `math::typeset_all` (about 3 ms, on a worker thread, results kept in memory per page) → the view builds one `Flow` per paragraph. Pages with 180 formulas (the heaviest today) should typeset in about 10 ms (estimated from 30 µs a formula); the first frame waits for neither: blocks are drawn as they come, formulas fill in.

## Agents

| Task | Level | Why (one line) |
| --- | --- | --- |
| W1 `naturae-wiki` API client and types | medium | known endpoints and headers; rate rules spelled out |
| W2 Demo world wiki content | light | copying files, credits and one script option |
| W3 Two groups in the side bar, page history | medium | navigation state over the existing app shell |
| W4 Showcase: subjects, popular, search, open in browser | medium | three lists over W1; debounce and status tags given |
| W5 Goldens for the Read screens | medium | follows phase 3 Task 13 |
| W6 "How this works" beside the star | medium | a fixed list and fixed sentences; honesty rules given |
| W7 Blocks parser into `naturae-wiki` | medium | the spike's parser with tests; grammar known from the census |
| W8 Formulas into `naturae-wiki` | medium | the spike's code; macros, errors and the prime workaround named |
| W9 The paragraph widget | high | line breaking, baselines, wide formulas, hit testing, text size and performance on 180-formula pages: many edge cases |
| W10 The native reader screen | medium | block views proven in the spike; layout rules given |
| W11 Offline cache and "Save for offline" | medium | a bounded disk cache with known headers |
| W12 Reader goldens | medium | fixtures and W18 rules |
| W13 Copy, find, text size, open in browser | medium | small features over the parsed blocks |
| W-S1 Site branch: page API additions | medium | headers, two fields and one route in the site's patterns |
| W-S2 Site branch: loopback sign-in for desktop | high | changes the sign-in hand-off, where a mistake gives an account to another program |
| W14 Sign-in in the app | high | PKCE, a loopback listener, the keychain: security-critical with known traps |
| W15 Reads, progress, saved papers, sign out | medium | bearer calls with known shapes |
| W16 Security and privacy review of the wiki section | high | adversarial reading of sessions, the listener, the cache and every URL |
| Reviews of W1–W13, W15, W-S1 | medium | |
| Reviews of W9, W14, W16, W-S2 and the final one | high | |

If an agent at a level fails a task, the next attempt goes one level up and the report says why.

## Order and parallelism

Each stage ends with something the owner can open.

1. **Stage 1, showcase.** W1 and W2 in parallel; then W3 (needs the phase 3 app shell, Task 5 there); then W4 and W5. *The owner opens the app on the demo world, browses subjects, popular pages and search, and opens a page in the browser.*
2. **Stage 2, beside the star.** W6 (needs W1, W3 and phase 3 Task 6). *The owner watches the demo work and follows a "How this works" link to the browser.*
3. **Stage 3, the native reader.** W7 and W8 in parallel; W-S1 in parallel with them (site worktree); then W9; then W10; then W11, W12, W13 in parallel. *The owner reads the demo pages in the app, offline too, night and day.*
4. **Stage 4, the account.** W-S2, then W14, then W15; then W16 and the final review. *The owner signs in against the demo site, marks a page as read, saves a paper, signs out, and checks that the computer kept working.*

---

### Task W1: `naturae-wiki`, the API client and types

**Files:** `Cargo.toml`, `crates/naturae-wiki/{Cargo.toml,src/lib.rs,src/api.rs,src/types.rs}`, `crates/naturae-wiki/tests/{api.rs,fixtures/*.json}`.

**Depends on:** nothing.

**Produces:** serde types for `/api/v1/subjects`, `/api/v1/subjects/{slug}`, `/api/v1/pages/{id}` (all fields the spike's `page.rs` reads, plus `area`, `last_modified`, `views`), `/api/v1/popular?subject=`, `/api/v1/papers`, `/api/v1/papers/{slug}?page=`, `/api/search?q=&limit=`; unknown fields ignored, missing optional fields allowed. A `Client` with a base address (loopback only in `e2e` builds, as phase 3), the W11 `User-Agent`, a foreground pool of 4, a background queue of 1 per second, `Retry-After` honoured, `308` followed for pages (the page's new id returned with it), `404` as `None`.

- [ ] **Step 1:** Write first: fixture JSON from the demo world for each endpoint; `page_fixture_parses`, `unknown_fields_are_ignored`, `moved_page_returns_its_new_id`, `user_agent_has_no_crawler_word` (checks against the site's crawler list copied into the test, with a comment naming `src/views/mod.rs`).
- [ ] **Step 2:** `background_requests_are_one_a_second` and `retry_after_is_honoured` against a local stub (reuse `http_stub.rs`).
- [ ] **Step 3:** Implement; clippy, fmt. Commit `feat(wiki): API client for the wiki`.

**Pass:** the tests; `cargo tree -p naturae-wiki` has no iced.

### Task W2: The demo world's wiki

**Files:** `tools/e2e/wiki-demo/{CREDITS.txt,content/**,figures/**,katex-macros.json}`, `tools/e2e/app-demo.sh`, `crates/naturae-transits/tests/support/e2e_harness.rs` (an option for the content folder), `tools/e2e/README.md`.

**Depends on:** nothing.

Copy about 15 pages from a `git archive` of the public content repository (never a working tree with local changes): the W13 pages, the spike's three, pages with a quote, `cases`, `vmatrix`, a wide display formula and two figures; their figures; `katex-macros.json`. Make three copies with `status: in-review` and `status: reviewed` (reviewer "A. Reviewer", a fictitious name). `CREDITS.txt` gives the licence, the source commit and the changes. The harness keeps using the site's fixture unless the demo passes the new folder.

- [ ] **Step 1:** The harness option and a test that the demo world's site serves `/api/v1/pages/mechanics/gravitation-and-central-forces/keplers-laws`.
- [ ] **Step 2:** Copy, credit, run `tools/e2e/app-demo.sh` once. Commit `test(e2e): wiki pages for the demo world`.

**Pass:** the owner runs the demo and opens a page of each status in a browser on the local site.

### Task W3: Two groups in the side bar, and page history

**Files:** `crates/naturae-app/src/{app.rs,view.rs,model.rs,text.rs}`, `crates/naturae-app/src/wiki/mod.rs`.

**Depends on:** phase 3 Task 5.

**Produces:** the W12 side bar (Read: Home, Search, Saved; Compute: Now, My stars, Signals, This computer; Account at the bottom), the last group remembered in the app's settings, a `Back`/`Forward` history for Read (Cmd/Ctrl-[ and ]), the product name from `PRODUCT_NAME`.

- [ ] **Step 1:** Tests on the model: `first_run_opens_read_when_not_linked`, `first_run_opens_now_when_linked`, `history_back_and_forward`, `computing_screens_unchanged` (the phase 3 goldens still match).
- [ ] **Step 2:** Implement. Commit `feat(app): read and compute in one side bar`.

**Pass:** the tests; the phase 3 goldens unchanged.

### Task W4: Showcase: subjects, most read, search

**Files:** `crates/naturae-app/src/wiki/{home.rs,search.rs}`, `crates/naturae-app/src/text.rs`.

**Depends on:** W1, W3.

**Produces:** Home: the subjects with their page counts, the most read pages (`/api/v1/popular`, the site's order), each with its status tag (W7). A subject: its areas and pages. Search: a field, 250 ms debounce, `limit=20`, results with title, area and status tag; Enter opens the first. In this stage a page opens in the browser (the address built from the client's base and the page id, never from the response).

- [ ] **Step 1:** Tests with W1's fixtures: `popular_keeps_the_site_order`, `search_waits_250_ms`, `status_tag_words` (the three site sentences), `page_url_is_built_from_the_base`.
- [ ] **Step 2:** Implement; screenshot the three screens with the demo world. Commit `feat(app): wiki subjects, most read and search`.

**Pass:** the tests; the owner browses the demo world.

### Task W5: Goldens for the Read screens

**Files:** `crates/naturae-app/tests/goldens/wiki/*`, the golden test file of phase 3 Task 13.

**Depends on:** W4, phase 3 Task 13.

- [ ] **Step 1:** Home, a subject, search with results and with none, both themes, 1x and 2x. Commit `test(app): goldens for the wiki screens`.

**Pass:** goldens recorded after a look; the wrapper refuses missing goldens (phase 3 trap).

### Task W6: "How this works" beside the star

**Files:** `crates/naturae-app/src/wiki/explain.rs`, `crates/naturae-app/src/screens/now.rs`, `crates/naturae-app/src/text.rs`.

**Depends on:** W1, W3, phase 3 Task 6.

**Produces:** the W13 card: the fixed list, each entry a page id and one sentence; titles and status from the API (cached); entries the site answers `404` for are dropped; nothing shown when the network is off and nothing is cached.

- [ ] **Step 1:** Tests: `the_card_never_changes_with_the_result` (same card for a report with a signal and without), `sentences_name_no_star`, `missing_pages_are_left_out`.
- [ ] **Step 2:** Implement; golden of Now with the card. Commit `feat(app): wiki pages that explain the search`.

**Pass:** the tests; the owner reads the card during the demo.

### Task W7: The blocks parser in `naturae-wiki`

**Files:** `crates/naturae-wiki/src/blocks.rs` (from `crates/wiki-spike/src/blocks.rs`), `crates/naturae-wiki/tests/fixtures/pages/*.json`.

**Depends on:** W1.

Move the spike's parser and its tests. Add: footnotes (pulldown-cmark's `footnote-reference` and `footnote-definition`), `pre > code`, `hr`, `del`, `sup`/`sub`, images inside paragraphs, links with `class="missing"`; anything else stays `Block::Unknown`, drawn as "This part is only on the website". Entities decoded. A size cap: pages over 2 MB of HTML are opened in the browser.

- [ ] **Step 1:** Tests first for each addition, from Markdown run through the site's renderer on its branch (W-S1) or hand-written HTML of the same shape.
- [ ] **Step 2:** `every_demo_page_parses` over the demo world's pages: no unknown block, every annotation found (count compared with the number of `class="katex"` spans).
- [ ] **Step 3:** Commit `feat(wiki): page HTML to blocks`.

**Pass:** the tests.

### Task W8: Formulas in `naturae-wiki`

**Files:** `crates/naturae-wiki/src/math.rs` (from the spike's `math.rs`), `crates/naturae-wiki/Cargo.toml`.

**Depends on:** W1.

Move the spike's code. Macros: the six built in, replaced by the site's list when `/api/v1/meta` has one (W4). Return SVG bytes and sizes in em. The prime: mathra sets `v_1'`, `v'_1` and `v_1^{\prime}` side by side (1.211 em wide) instead of stacked; in a probe `v_1^{\smash{\prime}}` comes out stacked (0.900 em, as wide as `v_1`). Rewrite a prime that follows a subscript that way before typesetting, check the 51 known formulas by eye against KaTeX (the census list as fixture), and drop the rewrite when mathra fixes it. Errors as W17. STIX Two only unless W3 says otherwise (one mathra feature less).

- [ ] **Step 1:** Tests: the spike's three, `prime_after_subscript_is_moved`, `error_returns_the_tex`, `site_macros_win`.
- [ ] **Step 2:** `all_census_formulas_typeset` as an `#[ignore]` test over a fixture of the 9,892 distinct formulas (about 1 MB, compressed), run by hand before a mathra update.
- [ ] **Step 3:** Commit `feat(wiki): formulas typeset by mathra`.

**Pass:** the tests; the ignored test run once, 0 failures.

### Task W9: The paragraph widget

**Files:** `crates/naturae-app/src/wiki/flow.rs` (from the spike's `flow.rs`).

**Depends on:** W8.

Start from the spike's widget (words measured once, formulas as SVG, one baseline per line, a strut per line, greedy breaking at spaces, link underlines across spaces, clicks on links and formulas). Add: breaking a wide inline formula is not possible, so a formula wider than the column gets a horizontal scroll of its own line instead of overflowing; a word wider than the column breaks at a character; no line starts with closing punctuation; text size (W6) changes the layout without re-typesetting; only visible lines are drawn (as now); a page of 180 formulas lays out in under 8 ms in a release build at 1x.

- [ ] **Step 1:** Unit tests on the layout function separated from drawing: baselines of text and formula lines equal, the strut, punctuation stays with a formula, long word, wide formula, empty paragraph, a `Break`.
- [ ] **Step 2:** A benchmark test (`#[ignore]`) on the heaviest demo page.
- [ ] **Step 3:** Commit `feat(app): a paragraph of words and formulas`.

**Pass:** the tests; the benchmark under 8 ms.

### Task W10: The native reader

**Files:** `crates/naturae-app/src/wiki/page.rs`, `crates/naturae-app/src/style.rs`, `crates/naturae-app/src/text.rs`; delete `crates/wiki-spike` and its workspace entry.

**Depends on:** W7, W9.

**Produces:** the spike's `view.rs` made real: crumbs (subject first), title, summary, the status line (W7), the prose blocks, display formulas centred with their own scroll when wide, figures on the light panel (from the cache, W11), tables in their own horizontal scroll, quotes, lists, code; "Builds on", "Leads to", "Cited by"; "Open on naturae.wiki". The side bar shows the contents; a click scrolls to the heading (the spike's operation). Links as W9.

- [ ] **Step 1:** Tests on the view model: `links_are_classified` (page, anchor, outside, missing), `contents_follow_the_headings`, `status_line_words`.
- [ ] **Step 2:** Implement; compare with Chrome on the demo world as the spike did (pictures kept in the task report, not in the repository). Commit `feat(app): read wiki pages in the app`.

**Pass:** the tests; the owner reads three demo pages side by side with the browser.

### Task W11: Offline cache

**Files:** `crates/naturae-wiki/src/cache.rs`, `crates/naturae-app/src/wiki/saved.rs`.

**Depends on:** W1, W10.

**Produces:** W10's disk cache (page JSON with the time fetched, figures with their `Cache-Control`), 200 MB cap, "Clear reading data" in settings, "Save for offline" for a subject (W11 rules: one a second, `Sec-Purpose: prefetch`, only already-opened pages until W-S1 is live). Pages open offline with a quiet "Saved copy from <date>".

- [ ] **Step 1:** Tests: `opened_page_reads_offline`, `cap_drops_least_recently_read`, `refresh_waits_for_max_age`, `prefetch_header_on_save_only`.
- [ ] **Step 2:** Commit `feat(wiki): read offline`.

**Pass:** the tests; the owner opens a page, stops the demo site, opens it again.

### Task W12: Reader goldens

**Files:** `crates/naturae-app/tests/goldens/wiki/page-*`, `crates/naturae-wiki/tests/fixtures/pages/*`.

**Depends on:** W10.

- [ ] **Step 1:** The four fixture pages (W18), top and an anchored middle, both themes, 1x and 2x. Commit `test(app): goldens for the reader`.

**Pass:** goldens recorded after a look.

### Task W13: Copy, find, text size, open in browser

**Files:** `crates/naturae-wiki/src/text.rs`, `crates/naturae-app/src/wiki/page.rs`, `crates/naturae-app/src/screens/computer.rs` (the text size setting).

**Depends on:** W10.

**Produces:** W5 (formula click copies TeX, "Copy link", "Copy text"), W20 (find), W6 (text size: 90 % to 150 %, Cmd/Ctrl-plus and minus, remembered), "Open on naturae.wiki" with Cmd/Ctrl-Shift-O.

- [ ] **Step 1:** Tests: `plain_text_keeps_tex`, `find_scrolls_to_the_block`, `text_size_bounds`.
- [ ] **Step 2:** Commit `feat(app): copy, find and text size in the reader`.

**Pass:** the tests.

### Task W-S1: Site branch: page API additions

**Files:** a **new** site worktree on branch `feat/app-reader` from the site's `main`: `src/web/reader_api.rs`, `src/views/mod.rs`, tests.

**Depends on:** nothing in this repository. Never pushed, never deployed.

**Produces:** on `/api/v1/pages/{id}`: an `ETag` (hash of the JSON) and `304` on `If-None-Match`; `reading_minutes` and `tags`, as the website shows them. Requests with `Sec-Purpose: prefetch` (or `Purpose: prefetch`) are not counted as views. `GET /api/v1/meta` with the KaTeX macros. An alias `/api/v1/search` of `/api/search`, so the app depends only on `v1`. Optional, only if the owner asks: `format=blocks`.

- [ ] **Step 1:** Tests first, in the site's style: `prefetch_is_not_a_view`, `etag_revalidates`, `meta_has_the_macros`, `page_has_reading_minutes_and_tags`.
- [ ] **Step 2:** The site's tests and clippy. Commit on the branch.

**Pass:** the site's tests; the owner reads the diff.

### Task W-S2: Site branch: loopback sign-in for the desktop

**Files:** the W-S1 worktree (or a second one), `src/accounts/web.rs`, `src/accounts/app.rs`, `templates/signin_app.html`, tests.

**Depends on:** W14 decision by the owner. Never pushed, never deployed.

**Produces:** the browser flow accepts `app_return=loopback:<port>` together with `app=<challenge>`; the port is a number in 1024–65535 and the target is always `http://127.0.0.1:<port>/naturae/signin`; the last page is the same tap-through page with that button and also shows the one-time code for the paste fallback (W14 option c). Codes, their minute of life and the PKCE exchange are unchanged.

- [ ] **Step 1:** Tests first: `loopback_target_is_built_by_the_site` (no host or path from the request reaches the page), `port_out_of_range_is_refused`, `code_works_once_with_the_verifier`, `no_redirect_only_a_button`.
- [ ] **Step 2:** The site's tests and clippy. Commit on the branch.

**Pass:** the site's tests; the owner reads the diff; reviewed at high.

### Task W14: Sign-in in the app

**Files:** `crates/naturae-wiki/src/account.rs`, `crates/naturae-app/src/wiki/account.rs`, keychain code beside phase 3's.

**Depends on:** W-S2 (against the demo world built from that branch), W3.

**Produces:** "Sign in" opens the browser on `<base>/signin?app=<challenge>&app_return=loopback:<port>`; the app listens on `127.0.0.1:<port>` for one `GET /naturae/signin?code=…`, answers with a plain "You can close this tab", closes the listener, exchanges code and verifier at `POST /api/v1/app/session`, stores the session in `wiki.naturae.account` / `session` (`.e2e` service in e2e builds, never touched by tests, as phase 3). The paste fallback when the listener cannot bind. A 10-minute timeout. Sign out deletes the site session (`DELETE /api/v1/me/sessions/{id}`) and the keychain item.

- [ ] **Step 1:** Tests first: `listener_takes_one_request_then_closes`, `listener_ignores_other_paths`, `verifier_never_sent_to_the_browser`, `session_not_in_debug_output`, `e2e_build_uses_the_e2e_account_service`, `tests_never_touch_the_keychain`.
- [ ] **Step 2:** Implement; sign in against the demo world (the site from W-S2). Commit `feat(app): sign in to naturae.wiki`.

**Pass:** the tests; the owner signs in and out on the demo world.

### Task W15: Reads, progress, saved papers

**Files:** `crates/naturae-wiki/src/api.rs` (account calls), `crates/naturae-app/src/wiki/{page.rs,saved.rs,account.rs}`.

**Depends on:** W14.

**Produces:** W16: "Mark as read" on a page; read pages ticked in lists; progress per subject on Home; Saved: the saved papers with their links (open in the browser); the Account screen showing the wiki account and the linked computer (from `/api/v1/me/computers`), with a warning when the computer is linked to another account (W15).

- [ ] **Step 1:** Tests with fixtures: `mark_read_puts_then_ticks`, `unmark_deletes`, `saved_papers_order`, `account_mismatch_warns`. A test that no account call is made without a session.
- [ ] **Step 2:** Commit `feat(app): reads and saved papers`.

**Pass:** the tests; the owner marks a page as read and sees it on the local website too.

### Task W16: Security and privacy review of the wiki section

**Depends on:** W1–W15.

Read adversarially: every URL the app opens or fetches (built from the base, never from a response); the loopback listener (bind address, one request, path, timeout, what it prints); the session in memory, logs, errors, panics, screenshots, the cache folder; the cache folder's permissions (`0700`/`0600`) and its contents (no session, no account data beyond read pages); request counts against W11 in a scripted session; the `User-Agent`; nothing contacts naturae.wiki in tests. Report findings with severity.

**Pass:** findings fixed or accepted by the owner in writing in the report.

## What the site would need

All on a local branch, none deployed without the owner (W-S1, W-S2):

1. `ETag` and `304` on the page API (revalidation without the full 65 KB).
2. Not counting views for requests with `Sec-Purpose: prefetch`.
3. `reading_minutes` and `tags` in the page JSON, as the website shows them.
4. `GET /api/v1/meta` with the KaTeX macros.
5. `/api/v1/search` beside `/api/search`.
6. The loopback return for the desktop sign-in, with the code shown for pasting.
7. Later, optional: `format=blocks` (W1), and approving the computing link with a signed-in app (W15).

## Checks only the owner can do

- Decisions W3, W7, W12, W14 (and, through it, W-S2).
- Each stage's look on the demo world, night and day, on this Mac's screen (2x) and on an external 1x screen if there is one.
- Sign in and out with a real provider configured on the local site; that the computer kept working.
- Reading a page with VoiceOver on the website, to word the download page's accessibility sentence honestly (W6).
- When to merge and deploy the site branch.

## Known traps

- **Every page fetch can be a view.** The site counts `GET /api/v1/pages/{id}` per reader per day. Prefetching links, the next page or search results would inflate "most read". Only the person's opening counts (W11).
- **The macros are not in the API.** A TeX annotation contains `\dd`, `\unit`, …; they are used 2,227 times; without them mathra refuses every formula that uses one.
- **The prime after a subscript.** mathra sets the prime and the subscript of `v_1'` side by side; KaTeX stacks them. 51 distinct formulas; W8 has the workaround.
- **iced has no text selection, no letter spacing, no accessibility tree.** Do not promise any of them.
- **iced sizes windows in its own points.** With a `scale_factor` the window size is multiplied by it; the spike's screenshots resize after learning the screen's scale.
- **The table widget has no style method in iced 0.14.2.** Its lines take the theme's colour; the app's custom theme decides it.
- **Figures are dark ink on a light panel in both themes** (the site's `--figure-bg`): never tint them with the text colour, as formulas are tinted.
- **The site's app sign-in page is never a redirect**, on purpose. Keep it a tap-through page with the loopback target too.
- **Two credentials, two keychain services.** `wiki.naturae.compute` and `wiki.naturae.account` never mix, and the e2e builds use the `.e2e` services of both.
- **Wiki content is CC BY-SA 4.0.** Copies in this repository carry the credit and the list of changes.

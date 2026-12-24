//! The Naturae desktop app.
//!
//! Usage:
//!   naturae-app [--theme night|day]
//!   naturae-app --screenshot OUT.png --fixture STATE [--events FILE.jsonl]
//!               [--theme night|day] [--at SECONDS] [--size WIDTHxHEIGHT]
//!   naturae-app --screenshot OUT.png --fixture STATE --headless
//!               [--theme night|day] [--scale 1|2]
//!   naturae-app --mark-sheet
//!
//! Without options the app works for naturae.wiki with this computer's
//! token from the OS keychain (the command line's, D9) and its state
//! folder. `--screenshot` draws one state of a recorded run (no network),
//! saves a PNG made by iced itself, and quits; `--at` sets the time of the
//! brand mark's animation in it, and `--size` the window's size in points
//! (1180x760 by default; at least the smallest the window allows). `--mark-sheet` shows only the brand mark.
//! With `--headless` no window is made at all: the picture is drawn in
//! memory by the software renderer, the same every time (it is what the
//! golden tests compare, tests/screens.rs), at 1 or 2 pixels to a point.
//! A state named `panel-STATE` is drawn in the small panel that hangs
//! under the menu-bar icon, at the panel's own size; `panel-notice-STATE`
//! is the panel as it comes down the first time the window is closed.
//!
//! While it works the app lives behind an icon in the menu bar (macOS) or
//! the tray: closing the window leaves the work going, and Quit is in the
//! panel, in the icon's menu and under Cmd-Q. One app works in one app
//! folder: a second launch tells the first to show its window, and exits.
//!
//! The demo build (feature `e2e`) works only against a site and a bucket on
//! this computer: it needs `--server`, `--bucket`, `--token-file` and
//! `--state-dir`, all four, and a build without the feature has none of
//! them (tests/arguments.rs). It can also save a picture of a Read screen
//! with what the test site answers, and quit, without starting the work:
//!   naturae-app --screenshot OUT.png --server http://127.0.0.1:PORT/
//!               --read home|subject:SLUG|search:WORDS|page:ID[#HEADING]
//!               [--theme …] [--size …]
//! With `--tour PREFIX` beside the four, it works with no window on the
//! screen until a few stars are sent, saves pictures of Now, My stars,
//! Signals and a star opened as `PREFIX-<screen>.png`, and quits: the
//! screens as real work fills them, for the demo's checks.
//! With `--rehearse SECONDS:STEP,…` beside the four, it does by itself
//! what a person would do on the window and the icon, each step that many
//! seconds after the start, and says on the standard error what it finds
//! before and after: `close` (the window), `click` (the icon), `toggle`
//! (Pause or Resume in the icon's menu), `show` (a second launch), `quit`
//! (Quit in the menu), `terminate` (what Cmd-Q does on macOS).

// No console window behind the app on Windows. A debug build keeps it, for its messages.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::time::Instant;

use naturae_app::app::{App, Background, Options, Rehearse, Start};
use naturae_app::fixtures::{self, Recording};
use naturae_app::login::Login;
use naturae_app::style::{self, Mode};
use naturae_app::{brand, view};
use time::UtcOffset;

const USAGE: &str = "usage: naturae-app [--theme night|day] [--background]
       naturae-app --screenshot OUT.png --fixture STATE [--events FILE.jsonl] [--theme night|day] [--at SECONDS] [--size WxH]
       naturae-app --screenshot OUT.png --fixture STATE --headless [--theme night|day] [--scale 1|2]
       naturae-app --mark-sheet";

#[cfg(feature = "e2e")]
const USAGE_E2E: &str = "the demo build works only against a test site on this computer: \
                         give --server, --bucket, --token-file and --state-dir";

#[derive(Default)]
struct Args {
    mode: Option<Mode>,
    screenshot: Option<PathBuf>,
    fixture: Option<String>,
    events: Option<PathBuf>,
    at: Option<f32>,
    size: Option<iced::Size>,
    mark_sheet: bool,
    /// A picture made with no window, and its pixels to a point.
    headless: bool,
    scale: Option<f32>,
    /// Started at login: no window, only the icon.
    background: bool,
    #[cfg(feature = "e2e")]
    server: Option<String>,
    #[cfg(feature = "e2e")]
    bucket: Option<String>,
    #[cfg(feature = "e2e")]
    token_file: Option<PathBuf>,
    #[cfg(feature = "e2e")]
    state_dir: Option<PathBuf>,
    #[cfg(feature = "e2e")]
    read: Option<String>,
    #[cfg(feature = "e2e")]
    tour: Option<PathBuf>,
    rehearsal: Vec<(u64, Rehearse)>,
}

/// `4:close,7:click`: the steps of a rehearsal and their seconds.
#[cfg(feature = "e2e")]
fn rehearsal(list: &str) -> Option<Vec<(u64, Rehearse)>> {
    list.split(',')
        .map(|item| {
            let (at, step) = item.split_once(':')?;
            let step = match step {
                "close" => Rehearse::Close,
                "click" => Rehearse::Click,
                "toggle" => Rehearse::Toggle,
                "show" => Rehearse::Show,
                "quit" => Rehearse::Quit,
                "terminate" => Rehearse::Terminate,
                _ => return None,
            };
            Some((at.parse().ok()?, step))
        })
        .collect()
}

fn states() -> String {
    fixtures::STATES
        .iter()
        .chain(naturae_app::wiki::fixtures::STATES.iter())
        .map(|(name, what)| format!("  {name:<20} {what}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn parse_args() -> Result<Args, String> {
    let mut args = Args::default();
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        let mut value = |what: &str| it.next().ok_or(format!("{a} takes {what}"));
        match a.as_str() {
            "--theme" => {
                args.mode = match value("night or day")?.as_str() {
                    "night" => Some(Mode::Night),
                    "day" => Some(Mode::Day),
                    _ => return Err("--theme takes night or day".into()),
                }
            }
            "--screenshot" => args.screenshot = Some(value("a file")?.into()),
            "--fixture" => args.fixture = Some(value("a state")?),
            "--events" => args.events = Some(value("a file")?.into()),
            "--at" => {
                let at = value("seconds")?.parse::<f32>().ok();
                args.at = Some(at.filter(|v| *v >= 0.0).ok_or("--at takes seconds")?);
            }
            "--size" => {
                let v = value("a size")?;
                let min = naturae_app::app::MIN_SIZE;
                let size = v
                    .split_once('x')
                    .and_then(|(w, h)| Some(iced::Size::new(w.parse().ok()?, h.parse().ok()?)))
                    .filter(|s: &iced::Size| s.width >= min.width && s.height >= min.height);
                args.size = Some(size.ok_or(format!(
                    "--size takes WIDTHxHEIGHT, at least {}x{}",
                    min.width, min.height
                ))?);
            }
            "--headless" => args.headless = true,
            "--scale" => {
                args.scale = match value("1 or 2")?.as_str() {
                    "1" => Some(1.0),
                    "2" => Some(2.0),
                    _ => return Err("--scale takes 1 or 2".into()),
                }
            }
            "--mark-sheet" => args.mark_sheet = true,
            naturae_app::login::BACKGROUND_FLAG => args.background = true,
            #[cfg(feature = "e2e")]
            "--server" => args.server = Some(value("an address")?),
            #[cfg(feature = "e2e")]
            "--bucket" => args.bucket = Some(value("an address")?),
            #[cfg(feature = "e2e")]
            "--token-file" => args.token_file = Some(value("a file")?.into()),
            #[cfg(feature = "e2e")]
            "--state-dir" => args.state_dir = Some(value("a folder")?.into()),
            #[cfg(feature = "e2e")]
            "--read" => args.read = Some(value("home, subject:SLUG, search:WORDS or page:ID")?),
            #[cfg(feature = "e2e")]
            "--tour" => args.tour = Some(value("the start of the pictures' names")?.into()),
            #[cfg(feature = "e2e")]
            "--rehearse" => {
                args.rehearsal = rehearsal(&value("SECONDS:STEP,…")?).ok_or(
                    "--rehearse takes SECONDS:STEP,… with the steps close, click, toggle, show, \
                     quit and terminate",
                )?;
            }
            "-h" | "--help" => return Err(format!("{USAGE}\n\nstates:\n{}", states())),
            other => return Err(format!("unexpected argument '{other}'\n{USAGE}")),
        }
    }
    #[cfg(feature = "e2e")]
    if args.read.is_some() {
        // A picture of a Read screen with the lists of the test site.
        if args.screenshot.is_none() || args.fixture.is_some() || args.server.is_none() {
            return Err("--read goes with --screenshot and --server, without --fixture".into());
        }
        return Ok(args);
    }
    if args.screenshot.is_some() != args.fixture.is_some() {
        return Err("--screenshot and --fixture go together".into());
    }
    if (args.at.is_some() || args.events.is_some() || args.size.is_some())
        && args.screenshot.is_none()
    {
        return Err("--at, --events and --size only work with --screenshot".into());
    }
    if (args.headless || args.scale.is_some())
        && (args.fixture.is_none()
            || args.at.is_some()
            || args.events.is_some()
            || args.size.is_some())
    {
        return Err(
            "--headless and --scale go with --screenshot and --fixture, \
             without --at, --events and --size"
                .into(),
        );
    }
    if args.scale.is_some() && !args.headless {
        return Err("--scale only works with --headless".into());
    }
    Ok(args)
}

/// Where the work goes in this build.
#[cfg(not(feature = "e2e"))]
fn live_setup(_args: &Args) -> Result<naturae_app::runner::Setup, String> {
    use std::sync::Arc;
    // The real site, the real bucket, the command line's keychain item and
    // state folder (D9).
    Ok(naturae_app::runner::Setup {
        server: naturae_client::api::COORDINATOR.to_string(),
        bucket: None,
        // Where the keychain cannot be used, the command line's token file.
        store: Arc::new(
            naturae_client::token::KeychainOrFile::default_for(false)
                .map_err(|e| format!("{e:#}"))?,
        ),
        state_dir: naturae_client::work::default_state_dir(false).map_err(|e| format!("{e:#}"))?,
    })
}

/// `http://127.0.0.1:<port>/`: the only kind of site the demo build names.
#[cfg(feature = "e2e")]
fn loopback(base: &str) -> bool {
    base.strip_prefix("http://127.0.0.1:")
        .and_then(|rest| rest.strip_suffix('/'))
        .and_then(|port| port.parse::<u16>().ok())
        .is_some_and(|port| port != 0)
}

/// The demo build: a loopback site and bucket, a token file and a state
/// folder, all named; nothing falls back to the real ones.
#[cfg(feature = "e2e")]
fn live_setup(args: &Args) -> Result<naturae_app::runner::Setup, String> {
    use std::sync::Arc;
    let (Some(server), Some(bucket), Some(token_file), Some(state_dir)) = (
        args.server.clone(),
        args.bucket.clone(),
        args.token_file.clone(),
        args.state_dir.clone(),
    ) else {
        return Err(USAGE_E2E.into());
    };
    if !loopback(&server) || !loopback(&bucket) {
        return Err("--server and --bucket must be http://127.0.0.1:<port>/".into());
    }
    Ok(naturae_app::runner::Setup {
        server,
        bucket: Some(bucket),
        store: Arc::new(naturae_client::token::TokenFile(token_file)),
        state_dir,
    })
}

/// The demo build's picture of a Read screen with what the test site
/// answers: `home`, `subject:SLUG`, `search:WORDS` or `page:ID[#HEADING]`
/// (a page in the reader, scrolled to a heading of it). Only the wiki is
/// asked; the work never starts.
#[cfg(feature = "e2e")]
fn live_read(args: &Args, offset: UtcOffset) -> Option<Result<Start, String>> {
    use naturae_app::wiki::{Place, Reading};
    let (read, path, server) = (
        args.read.as_deref()?,
        args.screenshot.clone()?,
        args.server.clone()?,
    );
    if !loopback(&server) {
        return Some(Err("--server must be http://127.0.0.1:<port>/".into()));
    }
    let mut reading = Reading::default();
    match read.split_once(':') {
        None if read == "home" => {}
        Some(("subject", slug)) => reading.history.go(Place::Subject(slug.to_string())),
        Some(("search", words)) => {
            reading.search.typed(words.to_string(), Instant::now());
            reading.history.go(Place::Search);
        }
        Some(("page", page)) => {
            // A page of the test site, and a heading of it to scroll to.
            let (id, anchor) = match page.split_once('#') {
                Some((id, anchor)) => (id, Some(anchor.to_string())),
                None => (page, None),
            };
            reading.reader.anchor = anchor;
            reading.history.go(Place::Page(id.to_string()));
        }
        _ => {
            return Some(Err(
                "--read takes home, subject:SLUG, search:WORDS or page:ID[#HEADING]".into(),
            ));
        }
    }
    let model = naturae_app::model::Model::new(time::OffsetDateTime::now_utc(), offset, true);
    Some(Ok(Start::Screenshot {
        model: Box::new(model),
        path,
        read: Some(Box::new(reading)),
        site: Some(server),
        screen: naturae_app::app::Screen::Now,
        records: Vec::new(),
        open: None,
        layout: naturae_app::settings::Layout::default(),
        panel: None,
    }))
}

#[cfg(not(feature = "e2e"))]
fn live_read(_args: &Args, _offset: UtcOffset) -> Option<Result<Start, String>> {
    None
}

/// Claims the app folder of `setup` for this launch; ends the program if
/// another app holds it. A folder that cannot be claimed at all (it
/// cannot be made, say) does not keep the app from working.
fn first_instance(setup: &naturae_app::runner::Setup) -> Option<naturae_app::instance::Instance> {
    use naturae_app::instance::{self, Claim};
    use naturae_app::platform::background::{Wake, send};
    let dir = setup.app_dir()?;
    match instance::claim(&dir, || send(Wake::Show)) {
        Ok(Claim::First(instance)) => Some(instance),
        Ok(Claim::Second { shown }) => {
            eprintln!(
                "{} is already running{}",
                brand::PRODUCT_NAME,
                if shown {
                    "; its window was asked to open"
                } else {
                    ""
                }
            );
            std::process::exit(0);
        }
        Err(why) => {
            eprintln!(
                "could not tell whether another {} is running: {why}",
                brand::PRODUCT_NAME
            );
            None
        }
    }
}

fn main() -> iced::Result {
    // Read while this is the only thread: the `time` crate refuses to read
    // the local time zone later on some systems. A change of the clock
    // (summer time) while the app runs shows times an hour off until the
    // next start.
    let offset = UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC);
    let launched = Instant::now();
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2);
        }
    };

    let start = if args.mark_sheet {
        Start::MarkSheet
    } else if let Some(read) = live_read(&args, offset) {
        match read {
            Ok(start) => start,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
    } else if let (Some(path), Some(state)) = (args.screenshot.clone(), args.fixture.clone()) {
        let recording = match &args.events {
            Some(file) => Recording::load(file),
            None => Recording::repository(),
        };
        if args.headless {
            // No window: the picture the golden tests compare, and out.
            let made = naturae_app::shot::render_fixture(
                &state,
                args.mode.unwrap_or(Mode::Night),
                args.scale.unwrap_or(1.0),
            )
            .and_then(|picture| picture.png())
            .and_then(|png| std::fs::write(&path, png).map_err(|e| e.to_string()));
            match made {
                Ok(()) => std::process::exit(0),
                Err(e) => {
                    eprintln!("{e}\n\nstates:\n{}", states());
                    std::process::exit(2);
                }
            }
        }
        let start = recording
            .map_err(|e| format!("{e:#}"))
            .and_then(|recording| naturae_app::shot::start(&state, &recording, path));
        match start {
            Ok(start) => start,
            Err(e) => {
                eprintln!("{e}\n\nstates:\n{}", states());
                std::process::exit(2);
            }
        }
    } else {
        match live_setup(&args) {
            #[cfg(feature = "e2e")]
            Ok(setup) if args.tour.is_some() => {
                Start::Tour(setup, args.tour.clone().unwrap_or_default())
            }
            Ok(setup) => Start::Live(setup),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
    };

    // One app in one app folder. A second launch tells the first to show
    // its window and ends here, before anything is asked of the site or
    // of the keychain.
    let background = matches!(start, Start::Live(_));
    let _instance = match &start {
        Start::Live(setup) => first_instance(setup),
        _ => None,
    };

    // Before the first request: the site tells the app and the command
    // line apart by this name.
    if naturae_client::api::set_client_name(brand::CLIENT_NAME).is_err() {
        eprintln!("the program's name was already fixed");
    }

    let options = Options {
        start,
        mode: args.mode,
        at: args.at,
        size: args.size,
        launched,
        offset,
        demo: cfg!(feature = "e2e"),
        outside: naturae_app::runner::Outside::real(),
        computer_name: None,
        background: if background {
            Background::Tray
        } else {
            Background::Off
        },
        rehearsal: args.rehearsal.clone(),
        // The demo build never installs itself at login.
        login: if !background {
            Login::none()
        } else if cfg!(feature = "e2e") {
            Login::demo()
        } else {
            Login::real()
        },
        hidden: args.background,
    };
    let mut app = iced::daemon(move || App::boot(options.clone()), App::update, view::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(App::theme)
        .scale_factor(App::scale_factor)
        .style(App::style)
        .antialiasing(true)
        .default_font(style::SANS);
    for font in style::FONT_FILES {
        app = app.font(font);
    }
    app.run()
}

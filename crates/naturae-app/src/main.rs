//! The Naturae desktop app.
//!
//! Usage:
//!   naturae-app [--theme night|day]
//!   naturae-app --screenshot OUT.png --fixture STATE [--events FILE.jsonl]
//!               [--theme night|day] [--at SECONDS] [--size WIDTHxHEIGHT]
//!   naturae-app --mark-sheet
//!
//! Without options the app works for naturae.wiki with this computer's
//! token from the OS keychain (the command line's, D9) and its state
//! folder. `--screenshot` draws one state of a recorded run (no network),
//! saves a PNG made by iced itself, and quits; `--at` sets the time of the
//! brand mark's animation in it, and `--size` the window's size in points
//! (1180x760 by default; at least the smallest the window allows). `--mark-sheet` shows only the brand mark.
//!
//! The demo build (feature `e2e`) works only against a site and a bucket on
//! this computer: it needs `--server`, `--bucket`, `--token-file` and
//! `--state-dir`, all four, and a build without the feature has none of
//! them (tests/arguments.rs).

use std::path::PathBuf;
use std::time::Instant;

use naturae_app::app::{App, Options, Start};
use naturae_app::fixtures::{self, Recording};
use naturae_app::style::{self, Mode};
use naturae_app::{brand, view};
use time::UtcOffset;

const USAGE: &str = "usage: naturae-app [--theme night|day]
       naturae-app --screenshot OUT.png --fixture STATE [--events FILE.jsonl] [--theme night|day] [--at SECONDS] [--size WxH]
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
    #[cfg(feature = "e2e")]
    server: Option<String>,
    #[cfg(feature = "e2e")]
    bucket: Option<String>,
    #[cfg(feature = "e2e")]
    token_file: Option<PathBuf>,
    #[cfg(feature = "e2e")]
    state_dir: Option<PathBuf>,
}

fn states() -> String {
    fixtures::STATES
        .iter()
        .map(|(name, what)| format!("  {name:<14} {what}"))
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
            "--mark-sheet" => args.mark_sheet = true,
            #[cfg(feature = "e2e")]
            "--server" => args.server = Some(value("an address")?),
            #[cfg(feature = "e2e")]
            "--bucket" => args.bucket = Some(value("an address")?),
            #[cfg(feature = "e2e")]
            "--token-file" => args.token_file = Some(value("a file")?.into()),
            #[cfg(feature = "e2e")]
            "--state-dir" => args.state_dir = Some(value("a folder")?.into()),
            "-h" | "--help" => return Err(format!("{USAGE}\n\nstates:\n{}", states())),
            other => return Err(format!("unexpected argument '{other}'\n{USAGE}")),
        }
    }
    if args.screenshot.is_some() != args.fixture.is_some() {
        return Err("--screenshot and --fixture go together".into());
    }
    if (args.at.is_some() || args.events.is_some() || args.size.is_some())
        && args.screenshot.is_none()
    {
        return Err("--at, --events and --size only work with --screenshot".into());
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
        store: Arc::new(naturae_client::token::Keychain),
        state_dir: naturae_client::work::default_state_dir(false).map_err(|e| format!("{e:#}"))?,
    })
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
    let loopback = |base: &str| {
        base.strip_prefix("http://127.0.0.1:")
            .and_then(|rest| rest.strip_suffix('/'))
            .and_then(|port| port.parse::<u16>().ok())
            .is_some_and(|port| port != 0)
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
    } else if let (Some(path), Some(state)) = (args.screenshot.clone(), args.fixture.clone()) {
        let recording = match &args.events {
            Some(file) => Recording::load(file),
            None => Recording::repository(),
        };
        let model = recording
            .map_err(|e| format!("{e:#}"))
            .and_then(|r| fixtures::model(&state, &r));
        match model {
            Ok(model) => Start::Screenshot {
                model: Box::new(model),
                path,
                read: None,
            },
            Err(e) => {
                eprintln!("{e}\n\nstates:\n{}", states());
                std::process::exit(2);
            }
        }
    } else {
        match live_setup(&args) {
            Ok(setup) => Start::Live(setup),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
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
    };
    let mut app = iced::daemon(move || App::boot(options.clone()), App::update, view::view)
        .title(App::title)
        .subscription(App::subscription)
        .theme(App::theme)
        .antialiasing(true)
        .default_font(style::SANS);
    for font in style::FONT_FILES {
        app = app.font(font);
    }
    app.run()
}

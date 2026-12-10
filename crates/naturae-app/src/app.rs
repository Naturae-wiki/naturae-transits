//! The iced program: the app's state, its messages, and what each one does.
//!
//! The app is an `iced::daemon` with one window for now (the menu-bar
//! panel and the tray come later). The work runs on its own thread
//! ([`crate::runner`]); its events arrive here as [`Message::Loop`] and
//! update the [`Model`], which the screens draw.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::window::{self, Screenshot};
use iced::{Size, Subscription, Task, system, theme};
use naturae_client::events::Event;
use time::{OffsetDateTime, UtcOffset};
use transit_protocol::MeResponse;

use crate::brand::PRODUCT_NAME;
use crate::mark;
use crate::model::{Curves, Model, Status};
use crate::preview::{self, SectorCurve, StarCurves};
use crate::runner::{self, Control, FromLoop, MeFailure, Setup};
use crate::style::Mode;
use crate::text;

/// Frames to wait before taking a screenshot, so fonts and layout settle.
const SCREENSHOT_AFTER_FRAMES: u32 = 8;
/// Longest wait for the loop when quitting (plan, "Pause, quit, sleep").
const QUIT_WAIT: Duration = Duration::from_secs(2);
/// The account's counts: asked at most this often after a result was sent,
/// and at least this often while working.
const ME_AFTER_SEND: Duration = Duration::from_secs(120);
const ME_EVERY: Duration = Duration::from_secs(15 * 60);
/// When the site has no star to give, the counts that say why are asked
/// for again, at most this often.
const ME_AFTER_NO_STAR: Duration = Duration::from_secs(60);
/// The demo build asks this often while working, so the counts of a
/// campaign that other volunteers of the demo world work on can be
/// watched as they move. The work itself is not paced.
const ME_EVERY_DEMO: Duration = Duration::from_secs(60);

/// The screens of the sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Now,
    Stars,
    Signals,
    Computer,
}

impl Screen {
    pub const ALL: [Screen; 4] = [
        Screen::Now,
        Screen::Stars,
        Screen::Signals,
        Screen::Computer,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Screen::Now => "Now",
            Screen::Stars => "My stars",
            Screen::Signals => "Signals",
            Screen::Computer => "This computer",
        }
    }
}

/// How the app was started.
#[derive(Clone)]
pub enum Start {
    /// Working: against `setup`.
    Live(Setup),
    /// A picture of `model`, saved to `path`, then exit.
    Screenshot { model: Box<Model>, path: PathBuf },
    /// The brand mark alone, to check how it is drawn.
    MarkSheet,
}

#[derive(Clone)]
pub struct Options {
    pub start: Start,
    pub mode: Option<Mode>,
    /// The time of the brand mark in a screenshot.
    pub at: Option<f32>,
    /// The window's size in a screenshot; the usual size otherwise.
    pub size: Option<Size>,
    pub launched: Instant,
    /// The local time zone, read at start-up while the program had one
    /// thread (the `time` crate refuses later on some systems).
    pub offset: UtcOffset,
    /// The demo build, against a test site on this computer.
    pub demo: bool,
}

pub struct App {
    pub model: Model,
    pub mode: Mode,
    /// True once the person picked a palette; then the system setting is ignored.
    mode_chosen: bool,
    pub screen: Screen,
    pub mark_clock: mark::Clock,
    pub mark_sheet: bool,
    pub caches: crate::chart::Caches,
    setup: Option<Setup>,
    token: Option<String>,
    control: Option<Control>,
    /// Counts the runs, so events of an old run are told apart.
    run: u64,
    me_asked: Option<Instant>,
    sent_since_me: bool,
    /// The site said "no star" since the counts were last asked for.
    no_star_since_me: bool,
    quitting: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    /// What the chart caches hold: the star shown, its sector, and whether
    /// its curves were read. A change clears them.
    drawn: Option<(uuid::Uuid, Option<u16>, bool)>,
}

#[derive(Debug, Clone)]
pub enum Message {
    Opened(window::Id),
    Token(Result<Option<String>, String>),
    Loop(u64, FromLoop),
    Me(Result<MeResponse, MeFailure>),
    /// The curves of a downloaded star were read.
    Curves(uuid::Uuid, Arc<StarCurves>),
    /// The person chose a sector of the star shown.
    ShowSector(u16),
    Tick,
    TogglePause,
    Nav(Screen),
    SetMode(Mode),
    SystemMode(theme::Mode),
    CloseRequested(window::Id),
    Frame,
    Shot(Screenshot),
}

/// The main window's usual size, and the smallest it may be made.
pub const SIZE: Size = Size::new(1180.0, 760.0);
pub const MIN_SIZE: Size = Size::new(980.0, 640.0);

/// The main window.
pub fn window_settings() -> window::Settings {
    window::Settings {
        size: SIZE,
        min_size: Some(MIN_SIZE),
        exit_on_close_request: false,
        #[cfg(target_os = "macos")]
        platform_specific: window::settings::PlatformSpecific {
            title_hidden: true,
            titlebar_transparent: true,
            fullsize_content_view: true,
        },
        ..window::Settings::default()
    }
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

impl App {
    pub fn boot(options: Options) -> (Self, Task<Message>) {
        let (model, setup, screenshot, mark_sheet) = match options.start {
            Start::Live(setup) => (
                Model::new(now(), options.offset, options.demo),
                Some(setup),
                None,
                false,
            ),
            Start::Screenshot { model, path } => (*model, None, Some(path), false),
            Start::MarkSheet => (
                Model::new(now(), options.offset, options.demo),
                None,
                None,
                true,
            ),
        };
        let mark_clock = match options.at {
            Some(t) => mark::Clock::Still(t),
            None if screenshot.is_some() => mark::Clock::Still(0.0),
            None if mark::reduce_motion() => mark::Clock::Still(0.0),
            None => mark::Clock::Running {
                start: options.launched,
            },
        };
        let (_, open) = window::open(window::Settings {
            size: options.size.unwrap_or(SIZE),
            ..window_settings()
        });
        let mut tasks = vec![open.map(Message::Opened)];
        if options.mode.is_none() && screenshot.is_none() {
            tasks.push(system::theme().map(Message::SystemMode));
        }
        if let Some(setup) = &setup {
            let setup = setup.clone();
            tasks.push(Task::perform(
                runner::blocking(move || setup.load_token()),
                Message::Token,
            ));
        }
        let app = App {
            model,
            mode: options.mode.unwrap_or(Mode::Night),
            mode_chosen: options.mode.is_some() || screenshot.is_some(),
            screen: Screen::Now,
            mark_clock,
            mark_sheet,
            caches: crate::chart::Caches::default(),
            setup,
            token: None,
            control: None,
            run: 0,
            me_asked: None,
            sent_since_me: false,
            no_star_since_me: false,
            quitting: false,
            screenshot,
            frames: 0,
            drawn: None,
        };
        (app, Task::batch(tasks))
    }

    pub fn title(&self, _window: window::Id) -> String {
        let name = if self.model.demo {
            format!("{PRODUCT_NAME} (test site)")
        } else {
            PRODUCT_NAME.to_string()
        };
        format!("{name} — {}", text::pill(&self.model.status))
    }

    fn set_mode(&mut self, mode: Mode) {
        if self.mode != mode {
            self.mode = mode;
            self.caches.clear();
        }
    }

    /// Starts a run of the loop with the token read at start.
    fn start_loop(&mut self) -> Task<Message> {
        let (Some(setup), Some(token)) = (self.setup.clone(), self.token.clone()) else {
            return Task::none();
        };
        self.run += 1;
        let run = self.run;
        self.model.started(now());
        let (control, events) = runner::spawn_loop(move || setup.parts(token));
        self.control = Some(control);
        Task::batch([
            Task::run(events, move |item| Message::Loop(run, item)),
            self.ask_me(),
        ])
    }

    /// Asks the site for the account's counts.
    fn ask_me(&mut self) -> Task<Message> {
        let (Some(setup), Some(token)) = (&self.setup, &self.token) else {
            return Task::none();
        };
        self.me_asked = Some(Instant::now());
        self.sent_since_me = false;
        self.no_star_since_me = false;
        Task::perform(
            runner::fetch_me(setup.server.clone(), token.clone()),
            Message::Me,
        )
    }

    fn me_due(&self) -> bool {
        let Some(asked) = self.me_asked else {
            return self.token.is_some();
        };
        let since = asked.elapsed();
        let every = if self.model.demo {
            ME_EVERY_DEMO
        } else {
            ME_EVERY
        };
        (self.sent_since_me && since >= ME_AFTER_SEND)
            || (self.no_star_since_me && since >= ME_AFTER_NO_STAR)
            || (self.model.status.is_running() && since >= every)
    }

    fn quit(&mut self) -> Task<Message> {
        self.quitting = true;
        if let Some(control) = &self.control
            && !control.quit(QUIT_WAIT)
        {
            eprintln!("quitting while an analysis runs; it is done again at the next start");
        }
        iced::exit()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        self.sync_caches();
        task
    }

    /// Clears the chart caches when what they hold is no longer on screen.
    fn sync_caches(&mut self) {
        let drawn = self.model.shown().map(|star| {
            (
                star.id,
                self.model.sector_shown(),
                matches!(star.curves, Curves::Ready(_)),
            )
        });
        if drawn != self.drawn {
            self.drawn = drawn;
            self.caches.clear();
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Opened(_) => {}
            Message::Token(Ok(Some(token))) => {
                self.token = Some(token);
                return self.start_loop();
            }
            Message::Token(Ok(None)) => self.model.not_connected(),
            Message::Token(Err(why)) => {
                self.model.status = Status::Error(format!("reading the token: {why}"));
            }
            Message::Loop(run, item) => {
                if run != self.run {
                    return Task::none();
                }
                match item {
                    FromLoop::Event(event) => {
                        let sent = matches!(event, Event::Sent { .. });
                        let no_star = matches!(event, Event::NoStar { ending: false, .. });
                        self.model.apply(&event, now());
                        if no_star {
                            self.no_star_since_me = true;
                            if self.me_due() {
                                return self.ask_me();
                            }
                        }
                        if let Event::Downloaded { id, files, .. } = event {
                            // Read off the window's thread: tens of
                            // milliseconds per sector.
                            return Task::perform(read_curves(files), move |curves| {
                                Message::Curves(id, curves)
                            });
                        }
                        if sent {
                            self.sent_since_me = true;
                            if self.me_due() {
                                return self.ask_me();
                            }
                        }
                    }
                    FromLoop::Ended(result) => {
                        self.control = None;
                        self.model.loop_ended(&result);
                        if self.quitting {
                            return iced::exit();
                        }
                    }
                }
            }
            Message::Me(Ok(me)) => self.model.me_arrived(me),
            Message::Me(Err(MeFailure::Offline)) => self.model.me_failed_offline(),
            Message::Me(Err(MeFailure::Refused)) => {}
            Message::Curves(id, curves) => self.model.curves_ready(id, curves),
            Message::ShowSector(sector) => self.model.show_sector(sector),
            Message::Tick => {
                self.model.tick(now());
                if self.me_due() {
                    return self.ask_me();
                }
            }
            Message::TogglePause => {
                if self.model.status.is_running() {
                    if let Some(control) = &self.control {
                        control.stop();
                        self.model.pause_asked();
                    }
                } else if self.control.is_none() {
                    return self.start_loop();
                }
            }
            Message::Nav(screen) => self.screen = screen,
            Message::SetMode(mode) => {
                self.mode_chosen = true;
                self.set_mode(mode);
            }
            Message::SystemMode(m) => {
                if !self.mode_chosen {
                    self.set_mode(if m == theme::Mode::Light {
                        Mode::Day
                    } else {
                        Mode::Night
                    });
                }
            }
            Message::CloseRequested(_) => {
                // Until the app keeps working in the menu bar, closing the
                // window quits.
                return self.quit();
            }
            Message::Frame => {
                if self.screenshot.is_some() {
                    self.frames += 1;
                    if self.frames == SCREENSHOT_AFTER_FRAMES {
                        return window::latest()
                            .and_then(window::screenshot)
                            .map(Message::Shot);
                    }
                }
            }
            Message::Shot(shot) => {
                if let Some(path) = &self.screenshot {
                    match save_png(path, &shot) {
                        Ok(()) => eprintln!(
                            "saved {} ({}x{} pixels, scale {})",
                            path.display(),
                            shot.size.width,
                            shot.size.height,
                            shot.scale_factor
                        ),
                        Err(e) => eprintln!("could not save {}: {e}", path.display()),
                    }
                }
                return iced::exit();
            }
        }
        Task::none()
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![window::close_requests().map(Message::CloseRequested)];
        if self.screenshot.is_some() {
            // Count real frames before taking the picture.
            subs.push(window::frames().map(|_| Message::Frame));
        } else if !self.mark_sheet {
            // The clock of the screen: "searched 2 min ago", today's date,
            // the account's counts. While a newer finished star waits for
            // its turn (D3), a little more often. Nothing else ticks: the
            // brand mark paces its own redraws.
            let every = if self.model.next.is_some() { 5 } else { 30 };
            subs.push(iced::time::every(Duration::from_secs(every)).map(|_| Message::Tick));
        }
        if !self.mode_chosen {
            subs.push(system::theme_changes().map(Message::SystemMode));
        }
        Subscription::batch(subs)
    }

    pub fn theme(&self, _window: window::Id) -> iced::Theme {
        match self.mode {
            Mode::Night => iced::Theme::Dark,
            Mode::Day => iced::Theme::Light,
        }
    }
}

/// Reads the downloaded files of a star on a thread of its own. A panic
/// there (a file the reader trips on) becomes "could not be read".
fn read_curves(
    files: Vec<(u16, Arc<[u8]>)>,
) -> impl Future<Output = Arc<StarCurves>> + Send + 'static {
    runner::blocking(move || {
        let sectors: Vec<u16> = files.iter().map(|(s, _)| *s).collect();
        let curves =
            std::panic::catch_unwind(|| preview::star_curves(&files)).unwrap_or_else(|_| {
                StarCurves {
                    sectors: sectors
                        .into_iter()
                        .map(|s| (s, SectorCurve::Unreadable("the reader failed".into())))
                        .collect(),
                }
            });
        Arc::new(curves)
    })
}

fn save_png(path: &std::path::Path, shot: &Screenshot) -> Result<(), Box<dyn std::error::Error>> {
    let file = std::io::BufWriter::new(std::fs::File::create(path)?);
    let mut encoder = png::Encoder::new(file, shot.size.width, shot.size.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&shot.rgba)?;
    writer.finish()?;
    Ok(())
}

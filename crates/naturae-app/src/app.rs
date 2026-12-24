//! The iced program: the app's state, its messages, and what each one does.
//!
//! The app is an `iced::daemon`: a main window, a small panel under the
//! icon in the menu bar or the tray, and the icon itself ([`crate::tray`]).
//! Closing the main window leaves the work going; the ways out are Quit
//! (in the panel, in the icon's menu, Cmd-Q), a signal, and the end of the
//! session, and each stops the work through the same
//! [`runner::Shutdown`]. The work runs on its own thread
//! ([`crate::runner`]); its events arrive here as [`Message::Loop`] and
//! update the [`Model`], which the screens draw. The window has two groups
//! of screens, reading and computing ([`crate::wiki`]); what happens on the
//! Read screens arrives as [`Message::Read`] and never touches the model
//! of the work.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::window::{self, Screenshot};
use iced::{Size, Subscription, Task, keyboard, system, theme};
use naturae_client::events::{Event, LoopError};
use naturae_client::work::AnalysisOverrun;
use time::{OffsetDateTime, UtcOffset};
use transit_protocol::MeResponse;

use crate::brand::PRODUCT_NAME;
use crate::history::{self, History};
use crate::login::Login;
use crate::mark;
use crate::model::{CapAction, RuleAction};
use crate::model::{Curves, FirstRun, LinkFailure, Model, Status};
use crate::platform::background::{self, Wake};
use crate::preview::{self, SectorCurve, StarCurves};
use crate::rules::{self, Machine, Overrides, PauseReason};
use crate::runner::{self, Control, FromLink, FromLoop, LinkControl, MeFailure, Outside, Setup};
use crate::screens::computer::{self, Folder};
use crate::settings::{self, Appearance, Settings};
use crate::star_icon::{Look, look_of};
use crate::style::Mode;
use crate::text;
use crate::tray;
use crate::wiki::{self, Failure, Group, Place, Reading, opening_group};

/// The rows of My stars and of Signals drawn at first, and added by each
/// "Show more".
pub const ROWS: usize = 200;

/// Frames to wait before taking a screenshot, so fonts and layout settle.
const SCREENSHOT_AFTER_FRAMES: u32 = 8;
/// How often the search field's clock is looked at while a search waits
/// for the end of the typing.
const SEARCH_CLOCK: Duration = Duration::from_millis(50);
/// How often a rehearsal looks at its list of steps.
const REHEARSAL_CLOCK: Duration = Duration::from_millis(250);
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

/// The screens of computing in the sidebar.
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
    /// The demo build's tour: working against `setup` with no window on
    /// the screen; once a few stars are sent, pictures of Now, My stars,
    /// Signals and a star opened are saved as `<prefix>-<screen>.png`,
    /// then exit. It shows the screens filled by real work.
    Tour(Setup, PathBuf),
    /// A picture of `model`, saved to `path`, then exit: the computing
    /// screen `screen` over the history `records` (with the star `open`
    /// opened, on My stars), or, with `read`, the Read screen it holds.
    /// With `site`, the lists of that Read screen are first asked of that
    /// site (the demo build: a test site on this computer), and the
    /// picture waits for them.
    Screenshot {
        model: Box<Model>,
        path: PathBuf,
        read: Option<Box<Reading>>,
        site: Option<String>,
        screen: Screen,
        records: Vec<history::Record>,
        open: Option<uuid::Uuid>,
        layout: settings::Layout,
        /// The picture is of the panel under the icon, not of the window;
        /// with `true`, of the panel as it comes down the first time the
        /// window is closed.
        panel: Option<bool>,
    },
    /// The brand mark alone, to check how it is drawn.
    MarkSheet,
}

/// How the app lives once its main window is closed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Background {
    /// It does not: closing the window quits (pictures, the tour).
    Off,
    /// Behind an icon in the menu bar or the tray, made once the event
    /// loop runs; signals and the system's own quit stop the work first.
    /// Only `main.rs` asks for this.
    Tray,
    /// As `Tray`, with the icon taken to be there and nothing asked of
    /// the system (tests).
    Assumed,
    /// As `Tray` on a system that shows no icon (tests of D23).
    NoTray,
}

/// The icon in the menu bar or the tray.
enum Tray {
    /// The app does not live in the background.
    Off,
    /// To be made when the first message arrives.
    Pending,
    /// There; without a handle when it is only taken to be (tests).
    There(Option<tray::Handle>),
    /// The system shows none (D23): closing the window asks first.
    Absent,
}

/// A step of the demo build's rehearsal: what a person would do on the
/// window and the icon, done by the app itself so that a run can be
/// checked without a hand on the mouse.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rehearse {
    /// Close the main window.
    Close,
    /// Click the icon.
    Click,
    /// "Pause" or "Resume" in the icon's menu.
    Toggle,
    /// A second launch said `show`.
    Show,
    /// "Quit" in the icon's menu.
    Quit,
    /// What Cmd-Q does on macOS: AppKit terminates the app.
    Terminate,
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
    /// The browser and the clock of a link (tests hand in their own).
    pub outside: Outside,
    /// The name offered for this computer at the first run; `None` asks
    /// the system for the host name.
    pub computer_name: Option<String>,
    /// Whether the app goes on behind an icon when its window is closed.
    pub background: Background,
    /// The demo build's rehearsal: each step, and the seconds after the
    /// start at which it is done.
    pub rehearsal: Vec<(u64, Rehearse)>,
    /// This computer's "start at login". `main.rs` hands in the real one;
    /// tests hand in one of a temporary home folder, or none.
    pub login: Login,
    /// Started at login (`--background`): no window, only the icon. A
    /// system that shows no icon gets the window all the same.
    pub hidden: bool,
}

pub struct App {
    pub model: Model,
    pub mode: Mode,
    /// True once the person picked a palette; then the system setting is ignored.
    mode_chosen: bool,
    /// Reading or computing: the group of screens the window is on.
    group: Group,
    /// False at a first run until it is known whether this computer is
    /// connected: that decides the group the window opens on.
    group_decided: bool,
    /// The Read screens: where the person is among them.
    pub reading: Reading,
    /// The app's own settings and the folder they are kept in (none in a
    /// screenshot).
    settings: Settings,
    app_dir: Option<PathBuf>,
    /// The wiki's reading API on the site (none in a picture of recorded
    /// states).
    wiki: Option<Arc<naturae_wiki::api::Client>>,
    /// The demo build's tour, when this run is one.
    tour: Option<Tour>,
    /// The writes to the app's folder under way; quitting waits for them.
    writes: runner::Writes,
    /// The saves of the settings asked for, and the newest one written.
    save_asked: u64,
    save_written: Arc<std::sync::Mutex<u64>>,
    /// What every way out does to the work first.
    shutdown: runner::Shutdown,
    /// The icon in the menu bar or the tray, and the frame of its pulse.
    tray: Tray,
    tray_step: u8,
    /// The main window, while it is open.
    main: Option<window::Id>,
    /// The panel under the icon, while it is open; whether it has had the
    /// keyboard (it closes when it loses it); whether it tells, this
    /// once, that the app keeps working behind the icon.
    panel: Option<window::Id>,
    panel_focused: bool,
    /// This computer's "start at login", what the system said of it last,
    /// and why the last change did not work.
    login: Login,
    login_on: bool,
    /// What the entry names when it is not this program.
    login_other: Option<String>,
    login_failed: Option<String>,
    panel_notice: bool,
    /// A picture of the panel is being made.
    panel_picture: bool,
    /// The window was closed where no icon can be shown: it asks whether
    /// to go on with no icon or to quit (D23).
    leaving: bool,
    rehearsal: Vec<(u64, Rehearse)>,
    /// This run is a rehearsal: what comes from outside is told as well.
    rehearsing: bool,
    launched: Instant,
    /// "How this works" on Now: the titles of its pages.
    explain: wiki::explain::Explain,
    /// True once the window is there. Nothing is asked of the wiki before:
    /// its lists are for a person who looks at them.
    window_open: bool,
    /// The computing screen shown when the window is on computing.
    pub screen: Screen,
    /// What this app saw of each star: My stars and Signals.
    pub history: History,
    /// The star opened on My stars, and the sector chosen for its chart.
    star_open: Option<uuid::Uuid>,
    star_sector: Option<u16>,
    /// How many rows of My stars or of Signals are drawn: a list of ten
    /// thousand would be slow to lay out.
    pub rows_shown: usize,
    pub mark_clock: mark::Clock,
    /// The system asks for less motion (read at start).
    system_calm: bool,
    /// A picture: the mark stands still whatever the settings say.
    mark_fixed: bool,
    /// Where the keyboard's ring is among the actions of the main window
    /// and of the panel (see [`crate::keys`]); `None` until Tab is used.
    pub ring: Option<usize>,
    pub panel_ring: Option<usize>,
    pub mark_sheet: bool,
    pub caches: crate::chart::Caches,
    /// The panel's own chart (another size than the window's).
    pub panel_caches: crate::chart::Caches,
    setup: Option<Setup>,
    token: Option<runner::Token>,
    control: Option<Control>,
    /// The cores of this computer (a picture says eight).
    pub cores: usize,
    /// The battery, the warmth and the idle time, as last read.
    machine: Machine,
    /// The rules Resume set aside, each until its state changes.
    set_aside: Overrides,
    /// The loop was started again after an analysis past its time limit,
    /// and no star went through since.
    overrun_restarted: bool,
    /// The loop was stopped to start again under other settings.
    restart: bool,
    /// "Disconnect this computer", while it is asked or under way.
    disconnect: Option<Disconnect>,
    /// The folders of "This computer", with their sizes once measured.
    folders: Vec<Folder>,
    /// Counts the runs, so events of an old run are told apart.
    run: u64,
    outside: Outside,
    /// The link in progress, and its number (as `run` for the loop).
    linking: Option<LinkControl>,
    link_run: u64,
    /// The name offered for this computer, once known, and whether the
    /// person typed another.
    computer_name: Option<String>,
    name_typed: bool,
    me_asked: Option<Instant>,
    sent_since_me: bool,
    /// The site said "no star" since the counts were last asked for.
    no_star_since_me: bool,
    quitting: bool,
    screenshot: Option<PathBuf>,
    frames: u32,
    /// What the chart caches hold: the star shown (on Now, or opened on My
    /// stars), its sector, and whether its curves were read. A change
    /// clears them.
    drawn: Option<(Screen, uuid::Uuid, Option<u16>, bool)>,
    /// Older stars whose icon has no brightness yet: (star, TIC, sector),
    /// filled one at a time.
    looks_to_fill: VecDeque<(uuid::Uuid, u64, u16)>,
    /// Where the opened star was opened from.
    star_from: Screen,
    /// Whether the standings of sent stars are being asked; and whether the
    /// site lacks the call, so they are not asked again until the next start.
    standings_asked: bool,
    standings_off: bool,
    /// The same for the list of the account's computers.
    devices_asked: bool,
    devices_off: bool,
    /// A page opened from a planet-search screen: that screen, and the page.
    page_from: Option<(Screen, String)>,
}

/// Disconnecting this computer, from "This computer": where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Disconnect {
    /// The person is asked; `waiting` finished results are not sent yet.
    Asking { waiting: usize },
    /// Confirmed: the loop is ending, after the star in hand.
    Stopping,
    /// The site is being told.
    Telling,
    /// The site did not confirm: this computer is still connected.
    Failed,
    /// The token is being deleted from this computer alone.
    Forgetting,
}

/// The tour of [`Start::Tour`]: where it is.
#[derive(Debug, Clone)]
struct Tour {
    prefix: PathBuf,
    started: Instant,
    /// The picture being taken; `None` while the work fills the screens.
    step: Option<usize>,
    frames: u32,
}

/// The pictures of a tour: the file's name, the screen, and whether the
/// newest sent star is opened.
const TOUR: [(&str, Screen, bool); 4] = [
    ("now", Screen::Now, false),
    ("my-stars", Screen::Stars, false),
    ("signals", Screen::Signals, false),
    ("my-star", Screen::Stars, true),
];
/// A tour takes its pictures once this many stars are sent, one of them
/// with a signal, and "How this works" is filled.
const TOUR_STARS: usize = 3;
/// Without a signal it waits this long, and for the rest this long.
const TOUR_SIGNAL_WAIT: Duration = Duration::from_secs(75);
const TOUR_LIMIT: Duration = Duration::from_secs(150);

#[derive(Debug, Clone)]
pub enum Message {
    Opened(window::Id),
    /// The token was read. It is carried in a type that never prints.
    Token(Result<Option<runner::Token>, String>),
    /// This computer's host name was read, to offer as its name.
    ComputerName(String),
    /// The person typed in the name field of the first run.
    NameChanged(String),
    /// "Connect this computer", "Try again", "Get a new code".
    Connect,
    Link(u64, FromLink),
    /// The person gave up the code on screen.
    CancelLink,
    /// "Open the page again": the code's page, in the browser.
    OpenLinkPage,
    OpenAccountPage,
    /// The account page was asked of the browser from Now; its address
    /// when it could not open.
    AccountPage(Option<String>),
    /// A page was asked of the browser; `false` when it could not open.
    PageOpened(bool),
    StartAtLogin(bool),
    /// The switch of "This computer": start at login, or no longer.
    LoginItem(bool),
    /// "Start working", at the end of the first run.
    StartWorking,
    /// "Connect again", when the site no longer knows this computer.
    ConnectAgain,
    /// The old token was deleted here (or could not be).
    Forgot(Result<(), String>),
    Loop(u64, FromLoop),
    Me(Result<MeResponse, MeFailure>),
    /// The curves of a downloaded star were read.
    Curves(uuid::Uuid, Arc<StarCurves>),
    /// The header of an older star's file was read for its icon; `None`
    /// when it could not be reached (tried again at the next start).
    LookFilled(uuid::Uuid, Option<Look>),
    /// What the site told about stars this computer sent.
    Standings(Result<Vec<transit_protocol::Standing>, runner::CallFailure>),
    /// The computers of the account, as the site listed them.
    Devices(Result<Vec<transit_protocol::AccountDevice>, runner::CallFailure>),
    /// The person chose a sector of the star shown.
    ShowSector(u16),
    /// A click on a star of My stars: it is opened.
    OpenStar(uuid::Uuid),
    /// "Show more", under a long list.
    ShowMore,
    /// "All stars": back to the list.
    CloseStar,
    /// A star opened from another screen (a signal of Signals): My stars
    /// shows it, and its back link returns there.
    OpenStarFrom(uuid::Uuid, Screen),
    /// The person chose a sector of the star opened.
    ShowStarSector(u16),
    Tick,
    TogglePause,
    /// The event loop runs: the first message of an app that lives behind
    /// an icon, which is made now (see [`crate::tray`]).
    Started,
    /// Something from outside the windows: the icon, a second launch, a
    /// signal.
    Wake(Wake),
    /// Show the main window ("Open window" in the panel).
    Show,
    PanelOpened(window::Id),
    /// A window has the keyboard, or lost it.
    Focus(window::Id, bool),
    /// The next frame of the icon's pulse.
    TrayPulse,
    /// Where no icon can be shown: go on working with no window, or keep
    /// the window after all.
    KeepWorking,
    StayOpen,
    /// The rehearsal's clock.
    Rehearse,
    /// A click on a computing screen of the sidebar.
    Nav(Screen),
    /// What happens on the Read screens.
    Read(wiki::Msg),
    /// The site's lists said which pages of "How this works" it has.
    Explained(Result<Vec<wiki::explain::Known>, Failure>),
    /// The settings were written (or could not be).
    SettingsSaved(Result<(), String>),
    SetMode(Mode),
    SystemMode(theme::Mode),
    /// "This computer": stars at a time,
    SetJobs(usize),
    /// the download speed in megabits per second,
    SetRate(f64),
    /// the daily download limit in megabytes (`None`: no limit),
    SetDailyCap(Option<u64>),
    /// a rule of when to work,
    SetRule(RuleChange),
    /// and the palette.
    SetAppearance(Appearance),
    SetLayout(settings::Layout),
    /// Everything a quarter larger, or not.
    SetLargerText(bool),
    /// The mark without movement, or as the system says.
    SetReduceMotion(bool),
    /// A key no field took, in a window.
    Key(window::Id, keyboard::Key, keyboard::Modifiers),
    /// "Disconnect this computer": asks first.
    Disconnect,
    DisconnectCancel,
    DisconnectConfirm,
    /// The site was told (or could not be).
    Disconnected(Result<(), String>),
    /// "Forget on this computer", once the site did not confirm: the token
    /// is deleted here and the site is not told.
    ForgetHere,
    ForgottenHere(Result<(), String>),
    /// The folders of "This computer" were measured.
    Folders(Vec<Folder>),
    /// "Show": a folder, in the system's file manager.
    ShowFolder(usize),
    FolderShown(bool),
    CloseRequested(window::Id),
    /// Stop the work and leave.
    Quit,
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

/// The panel under the icon: no frame, above other windows, its corners
/// its own.
fn panel_settings(position: window::Position, notice: bool) -> window::Settings {
    window::Settings {
        size: tray::panel_size(notice),
        position,
        resizable: false,
        decorations: false,
        transparent: true,
        level: window::Level::AlwaysOnTop,
        exit_on_close_request: false,
        ..window::Settings::default()
    }
}

/// A change of one rule of when to work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleChange {
    Battery(bool),
    Warm(bool),
    /// Minutes without a key or the mouse; `None`: at any time.
    Idle(Option<u32>),
    /// The hours, in minutes after midnight; `None`: any hour.
    Between(Option<(u16, u16)>),
}

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

/// The keyboard coming to a window or leaving it.
fn focus_of(event: iced::Event, _: iced::event::Status, id: window::Id) -> Option<Message> {
    match event {
        iced::Event::Window(window::Event::Focused) => Some(Message::Focus(id, true)),
        iced::Event::Window(window::Event::Unfocused) => Some(Message::Focus(id, false)),
        _ => None,
    }
}

impl App {
    pub fn boot(options: Options) -> (Self, Task<Message>) {
        let mut reading = Reading::default();
        // A screenshot shows the group its state belongs to.
        let mut group = Some(Group::Compute);
        let mut wiki_site = None;
        let mut screen = Screen::Now;
        let mut picture_layout = settings::Layout::default();
        let mut star_open = None;
        let mut history = History::memory();
        let mut tour = None;
        let (mut panel_picture, mut panel_notice) = (false, false);
        let (mut model, setup, screenshot, mark_sheet) = match options.start {
            start @ (Start::Live(_) | Start::Tour(..)) => {
                let setup = match start {
                    Start::Tour(setup, prefix) => {
                        tour = Some(Tour {
                            prefix,
                            started: options.launched,
                            step: None,
                            frames: 0,
                        });
                        setup
                    }
                    Start::Live(setup) => {
                        group = None;
                        setup
                    }
                    _ => unreachable!("matched above"),
                };
                wiki_site = Some(setup.server.clone());
                (
                    Model::new(now(), options.offset, options.demo),
                    Some(setup),
                    None,
                    false,
                )
            }
            Start::Screenshot {
                model,
                path,
                read,
                site,
                screen: on,
                records,
                open,
                layout,
                panel,
            } => {
                picture_layout = layout;
                panel_picture = panel.is_some();
                panel_notice = panel == Some(true);
                screen = on;
                star_open = open;
                history = History::of(records);
                if let Some(read) = read {
                    reading = *read;
                    group = Some(Group::Read);
                    wiki_site = site;
                }
                (*model, None, Some(path), false)
            }
            Start::MarkSheet => (
                Model::new(now(), options.offset, options.demo),
                None,
                None,
                true,
            ),
        };
        // The group used last, from the app's settings (a small file of
        // this computer). At a first run there is none: the window is on
        // computing until the token has been looked for, then on reading
        // if this computer is not connected.
        let app_dir = setup.as_ref().and_then(Setup::app_dir);
        // The wiki is read from the site the work goes to. A site the
        // client refuses (it accepts naturae.wiki and, in the demo build,
        // a test site on this computer) leaves the Read screens without
        // lists, and says so.
        let wiki = wiki_site.and_then(|site| match naturae_wiki::api::Client::new(&site) {
            Ok(client) => Some(Arc::new(client)),
            Err(why) => {
                eprintln!("the wiki cannot be read: {why}");
                None
            }
        });
        let (mut settings, notes) = app_dir
            .as_deref()
            .map(settings::load_noted)
            .unwrap_or_default();
        for note in notes {
            eprintln!("{note}");
        }
        if screenshot.is_some() {
            settings.layout = picture_layout;
        }
        // The history is kept beside the settings. A folder that cannot be
        // used leaves it in memory, and My stars says so.
        if let (Some(dir), Some(setup)) = (&app_dir, &setup) {
            history = History::open(dir, &setup.state_dir).unwrap_or_else(|why| {
                eprintln!("the history cannot be kept: {why}");
                History::memory().failed(why.to_string())
            });
            // "Today" counts on from what was sent earlier today.
            model.sent_before(history.sent_on(model.today, model.offset));
        }
        // A picture shows a computer plugged in, cool and left alone.
        let machine = match &setup {
            Some(_) => (options.outside.machine)(),
            None => Machine {
                on_battery: Some(false),
                thermal: Some(rules::Thermal::Nominal),
                idle_seconds: Some(600),
            },
        };
        let (cores, folders) = match &setup {
            Some(setup) => (
                crate::platform::cores(),
                computer::folders(&setup.state_dir, app_dir.as_deref()),
            ),
            None => (computer::PICTURE_CORES, computer::picture_folders()),
        };
        // The palette: the one asked for at start, or the one chosen in
        // "This computer"; otherwise the system's.
        let mode = options.mode.or(match settings.appearance {
            Appearance::Night => Some(Mode::Night),
            Appearance::Day => Some(Mode::Day),
            Appearance::System => None,
        });
        let explain = match (&app_dir, &screenshot) {
            (Some(dir), _) => wiki::explain::Explain::kept(dir, (options.outside.now)(), now()),
            (None, Some(_)) => wiki::explain::Explain::fixed(wiki::explain::fixture()),
            (None, None) => wiki::explain::Explain::default(),
        };
        let group = group.or(settings.last_group);
        let mark_fixed = options.at.is_some() || screenshot.is_some();
        // The system's setting is asked only where the mark would move.
        let system_calm = !mark_fixed && mark::reduce_motion();
        let mark_clock = match options.at {
            Some(t) => mark::Clock::Still(t),
            None if screenshot.is_some() => mark::Clock::Still(0.0),
            None if system_calm || settings.reduce_motion => mark::Clock::Calm {
                start: options.launched,
            },
            None => mark::Clock::Running {
                start: options.launched,
            },
        };
        // Started at login: no window until it is asked for at the icon.
        let hidden = options.hidden
            && matches!(options.background, Background::Tray | Background::Assumed)
            && screenshot.is_none()
            && tour.is_none();
        let (main, open) = window::open(if panel_picture {
            window::Settings {
                visible: false,
                ..panel_settings(window::Position::Default, panel_notice)
            }
        } else {
            window::Settings {
                size: options.size.unwrap_or(SIZE),
                // A picture needs no window on the screen: it is drawn
                // all the same, and saved.
                visible: screenshot.is_none() && tour.is_none(),
                ..window_settings()
            }
        });
        let (main, mut tasks) = if hidden {
            (None, Vec::new())
        } else {
            (Some(main), vec![open.map(Message::Opened)])
        };
        // A demo build never installs itself, whatever it was handed.
        let login = if options.demo && options.login.can_change() {
            Login::demo()
        } else {
            options.login
        };
        // An entry that names another place is shown on "This computer"
        // and changed only by the switch: never rewritten here.
        let login_other = login.names_other();
        let login_on = login.enabled();
        let writes = runner::Writes::default();
        let shutdown = runner::Shutdown::new(writes.clone());
        if !options.rehearsal.is_empty() {
            shutdown.tell();
        }
        let tray = match options.background {
            Background::Off => Tray::Off,
            Background::Tray => {
                // The icon needs the event loop, which runs from the
                // first message on.
                tasks.push(Task::done(Message::Started));
                background::watch_signals(shutdown.clone());
                Tray::Pending
            }
            Background::Assumed => Tray::There(None),
            Background::NoTray => Tray::Absent,
        };
        if mode.is_none() && screenshot.is_none() {
            tasks.push(system::theme().map(Message::SystemMode));
        }
        // Stars searched before the app kept their brightness: their
        // icon is filled from the public archive, a header at a time. Not
        // in the demo build, which talks to this computer only.
        let mut looks_to_fill: VecDeque<_> = if setup.is_some() && !options.demo {
            history.missing_looks().into()
        } else {
            VecDeque::new()
        };
        if let Some(next) = looks_to_fill.pop_front() {
            tasks.push(fill_look(next));
        }
        if let Some(setup) = &setup {
            let setup = setup.clone();
            tasks.push(Task::perform(
                runner::blocking(move || setup.load_token()),
                Message::Token,
            ));
            if options.computer_name.is_none() {
                // Asks the system (a command on some): not on this thread.
                tasks.push(Task::perform(
                    runner::blocking(naturae_client::api::default_label),
                    Message::ComputerName,
                ));
            }
        }
        let app = App {
            model,
            mode: mode.unwrap_or(Mode::Night),
            mode_chosen: mode.is_some() || screenshot.is_some(),
            group: group.unwrap_or(Group::Compute),
            group_decided: group.is_some(),
            reading,
            settings,
            app_dir,
            wiki,
            tour,
            writes,
            save_asked: 0,
            save_written: Arc::default(),
            shutdown,
            tray,
            tray_step: 0,
            main,
            login,
            login_on,
            login_other,
            login_failed: None,
            panel: None,
            panel_focused: false,
            panel_notice,
            panel_picture,
            leaving: false,
            rehearsing: !options.rehearsal.is_empty(),
            rehearsal: options.rehearsal,
            launched: options.launched,
            explain,
            window_open: false,
            screen,
            history,
            star_open,
            star_sector: None,
            rows_shown: ROWS,
            mark_clock,
            system_calm,
            mark_fixed,
            ring: None,
            panel_ring: None,
            mark_sheet,
            caches: crate::chart::Caches::default(),
            panel_caches: crate::chart::Caches::default(),
            setup,
            token: None,
            control: None,
            cores,
            machine,
            set_aside: Overrides::default(),
            overrun_restarted: false,
            restart: false,
            disconnect: None,
            folders,
            run: 0,
            outside: options.outside,
            linking: None,
            link_run: 0,
            computer_name: options.computer_name,
            name_typed: false,
            me_asked: None,
            sent_since_me: false,
            no_star_since_me: false,
            quitting: false,
            screenshot,
            frames: 0,
            drawn: None,
            looks_to_fill,
            star_from: Screen::Stars,
            standings_asked: false,
            standings_off: false,
            devices_asked: false,
            devices_off: false,
            page_from: None,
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

    /// Whether the work loop runs.
    pub fn is_working(&self) -> bool {
        self.control.is_some()
    }

    /// The app's settings: the choices of "This computer".
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// The folders of "This computer".
    pub fn folders(&self) -> &[Folder] {
        &self.folders
    }

    /// "Disconnect this computer", while it is asked or under way.
    pub fn disconnect(&self) -> Option<&Disconnect> {
        self.disconnect.as_ref()
    }

    /// The battery, the warmth and the idle time, as last read.
    pub fn machine(&self) -> &Machine {
        &self.machine
    }

    /// The bytes downloaded today (local time), from the history.
    pub fn downloaded_today(&self) -> u64 {
        self.history
            .downloaded_on(self.model.today, self.model.offset)
    }

    /// Writes the settings, off the window's thread.
    fn save_settings(&mut self) -> Task<Message> {
        let Some(dir) = self.app_dir.clone() else {
            return Task::none();
        };
        let settings = self.settings.clone();
        // Each save is written on a thread of its own. Two made one after
        // the other may be written in either order: the older one then
        // gives way, so the file ends with the newest choices.
        self.save_asked += 1;
        let (asked, written) = (self.save_asked, Arc::clone(&self.save_written));
        Task::perform(
            self.writes.run(move || {
                let mut written = written.lock().unwrap_or_else(|e| e.into_inner());
                if *written > asked {
                    return Ok(());
                }
                *written = asked;
                settings::save(&dir, &settings).map_err(|e| e.to_string())
            }),
            Message::SettingsSaved,
        )
    }

    /// The loop works under the settings it started with: a change of
    /// them ends it after the star in hand, and it starts again.
    fn restart_loop(&mut self) {
        if let Some(control) = &self.control {
            control.stop();
            self.restart = true;
        }
    }

    /// The rules of when to work that hold now, on a fresh reading of
    /// the computer.
    fn rules_holding(&mut self) -> Vec<PauseReason> {
        self.machine = (self.outside.machine)();
        let local = now().to_offset(self.model.offset);
        rules::holding(&self.settings, &self.machine, local)
    }

    /// Follows the rules of when to work (every tick, at most half a
    /// minute apart, and when a rule is changed): a rule that holds stops
    /// the loop as Pause does, so no new star is claimed; when none holds
    /// any more, the work it paused goes on.
    fn check_rules(&mut self) -> Task<Message> {
        let holding = self.rules_holding();
        let reason = self.set_aside.first(&holding);
        match self.model.rule_action(reason) {
            RuleAction::Stop(reason) => {
                if let Some(control) = &self.control {
                    control.stop();
                    self.restart = false;
                    self.model.rule_asked(reason);
                }
            }
            RuleAction::Start => return self.start_loop(),
            RuleAction::Say(reason) => self.model.status = Status::Rule(reason),
            RuleAction::None => {}
        }
        Task::none()
    }

    /// Follows the daily download limit: at the limit the loop is asked to
    /// stop, so no new star is claimed; once the limit no longer holds
    /// (after midnight, or raised) the work it paused goes on.
    fn check_cap(&mut self) -> Task<Message> {
        let cap = self.settings.daily_cap_mb;
        let action = self
            .model
            .cap_action(self.downloaded_today(), self.settings.daily_cap_bytes());
        match (action, cap) {
            (CapAction::Stop, Some(cap_mb)) => {
                if let Some(control) = &self.control {
                    control.stop();
                    self.restart = false;
                    self.model.limit_asked(cap_mb);
                }
            }
            (CapAction::Start, _) => return self.start_loop(),
            // Still at the limit: the one in force is the one said.
            (_, Some(cap_mb)) if matches!(self.model.status, Status::DailyLimit { .. }) => {
                self.model.status = Status::DailyLimit { cap_mb };
            }
            _ => {}
        }
        Task::none()
    }

    /// This computer is no longer connected (the site forgot it, or the
    /// token was deleted here): back to the first run, and an app that
    /// has nothing to work with no longer starts at login.
    fn disconnected(&mut self) {
        self.disconnect = None;
        self.token = None;
        self.me_asked = None;
        self.linking = None;
        self.screen = Screen::Now;
        self.model.not_connected();
        self.offer_name();
        if self.login.can_change() && self.login.enabled() {
            self.set_login_item(false);
        }
    }

    /// Tells the site to forget this computer, once no loop runs.
    fn unlink(&mut self) -> Task<Message> {
        let Some(setup) = self.setup.clone() else {
            self.disconnect = None;
            return Task::none();
        };
        self.disconnect = Some(Disconnect::Telling);
        Task::perform(
            runner::blocking(move || setup.disconnect()),
            Message::Disconnected,
        )
    }

    /// Measures the folders of "This computer", off the window's thread.
    fn measure(&self) -> Task<Message> {
        if self.setup.is_none() {
            return Task::none();
        }
        let folders = self.folders.clone();
        Task::perform(
            runner::blocking(move || computer::measured(folders)),
            Message::Folders,
        )
    }

    /// Reading or computing: the group of screens the window is on.
    pub fn group(&self) -> Group {
        self.group
    }

    /// The links of "How this works" on Now: the same whatever the star
    /// and its result, and none while the site's lists are not known.
    pub fn how_this_works(&self) -> Vec<wiki::explain::Link> {
        self.explain.links()
    }

    /// Asks the site for the titles of "How this works", when the card
    /// would be seen (the window is on Now, on a connected computer) and
    /// they were never had or are a day old. The site's lists only, never
    /// a page (plan, decision W11).
    fn load_explain(&mut self) -> Task<Message> {
        if !self.window_open
            || self.group != Group::Compute
            || self.screen != Screen::Now
            || self.model.connecting.is_some()
        {
            return Task::none();
        }
        let Some(client) = self.wiki.clone() else {
            return Task::none();
        };
        if !self.explain.start((self.outside.now)()) {
            return Task::none();
        }
        Task::perform(
            runner::blocking(move || wiki::explain::fetch(&client)),
            Message::Explained,
        )
    }

    /// The star opened on My stars, if one is.
    pub fn star_open(&self) -> Option<uuid::Uuid> {
        self.star_open
    }

    /// The planet-search screen `place` was opened from, when it is the
    /// page opened from there.
    pub fn page_from(&self, place: &Place) -> Option<Screen> {
        match (place, &self.page_from) {
            (Place::Page(id), Some((screen, from))) if id == from => Some(*screen),
            _ => None,
        }
    }

    /// The screen the opened star was opened from, where its back link goes.
    pub fn star_from(&self) -> Screen {
        self.star_from
    }

    /// The sector the person chose for the opened star's chart.
    pub fn star_sector(&self) -> Option<u16> {
        self.star_sector
    }

    /// At a first run, the group follows whether this computer is
    /// connected; once decided (or chosen by the person) it stays.
    fn decide_group(&mut self, linked: bool) {
        if !self.group_decided {
            self.group_decided = true;
            self.group = opening_group(None, linked);
        }
    }

    /// The person chose a group: it is shown, and remembered for the next
    /// start when it is not the one already kept.
    fn choose_group(&mut self, group: Group) -> Task<Message> {
        self.group = group;
        self.group_decided = true;
        if self.settings.last_group == Some(group) {
            return Task::none();
        }
        self.settings.last_group = Some(group);
        self.save_settings()
    }

    /// What happens on the Read screens.
    fn read(&mut self, msg: wiki::Msg) -> Task<Message> {
        use wiki::Msg;
        let now = (self.outside.now)();
        match msg {
            Msg::Go(place) => {
                self.page_from = None;
                self.reading.history.go(place);
                self.arrive()
            }
            Msg::Back => {
                self.reading.history.back();
                self.arrive()
            }
            Msg::Forward => {
                self.reading.history.forward();
                self.arrive()
            }
            Msg::Typed(text) => {
                self.reading.search.typed(text, now);
                Task::none()
            }
            Msg::SearchTick => match self.reading.search.due(now) {
                Some((asked, query)) => self.search(asked, query),
                None => Task::none(),
            },
            Msg::Submit => {
                if let Some(hit) = self.reading.search.first() {
                    let id = hit.slug.clone();
                    return self.read_page(id, None);
                }
                match self.reading.search.at_once() {
                    Some((asked, query)) => self.search(asked, query),
                    None => Task::none(),
                }
            }
            Msg::Open(id) => {
                // A page opened from a planet-search screen goes back there.
                self.page_from = (self.group == Group::Compute).then(|| (self.screen, id.clone()));
                self.read_page(id, None)
            }
            Msg::Link(href) => match wiki::page::classify(&href, false) {
                wiki::page::Target::Page { id, anchor } => self.read_page(id, anchor),
                wiki::page::Target::Anchor(anchor) => wiki::page::scroll_to_anchor(&anchor),
                wiki::page::Target::Outside { url, host } => {
                    // Its host is shown first; the person decides.
                    self.reading.reader.outside = Some((url, host));
                    Task::none()
                }
                wiki::page::Target::Missing | wiki::page::Target::Nothing => Task::none(),
            },
            Msg::Anchor(anchor) => wiki::page::scroll_to_anchor(&anchor),
            Msg::Scrolled(offset) => {
                if let Place::Page(id) = self.reading.history.current().clone()
                    && let Some(doc) = self.reading.reader.doc_mut(&id)
                {
                    doc.offset = offset;
                }
                Task::none()
            }
            Msg::Outside(open) => match (self.reading.reader.outside.take(), open) {
                (Some((url, _)), true) => self.browse(url),
                _ => Task::none(),
            },
            Msg::Browse => match self.reading.history.current().clone() {
                Place::Page(id) => self.open_wiki_page(&id),
                _ => Task::none(),
            },
            Msg::Page(id, result) => {
                let came = matches!(result, Ok(Some(_)));
                // A page the site has no more is still read from its copy.
                let result = match result {
                    Ok(None) if self.reading.saved.has(&id) => Err(Failure::Other),
                    other => other,
                };
                let figures = self.reading.reader.arrived(&id, result, now);
                let mut tasks = Vec::new();
                if let Some(client) = &self.wiki {
                    for src in figures {
                        let (client, asked) = (Arc::clone(client), src.clone());
                        // A few at a time, on the pool's threads; the
                        // bytes are checked there before anything draws
                        // them. A refusal, a failure and a panic all end
                        // as a figure that could not be loaded.
                        tasks.push(Task::perform(
                            runner::FIGURES.run(move || {
                                let bytes = client.figure(&asked).ok().flatten()?;
                                wiki::figure::check(bytes, wiki::page::FIGURE_COLUMN).ok()
                            }),
                            move |figure| Message::Read(Msg::Figure(src.clone(), figure.flatten())),
                        ));
                    }
                }
                if came {
                    tasks.push(self.refresh_kept(&id));
                }
                if *self.reading.history.current() == Place::Page(id) {
                    tasks.push(self.settle_page());
                }
                Task::batch(tasks)
            }
            Msg::Figure(src, figure) => {
                use wiki::page::Figure;
                // Only a figure still awaited: its page may have been let
                // go of since.
                if let Some(awaited @ Figure::Loading) = self.reading.reader.figures.get_mut(&src) {
                    *awaited = figure.map_or(Figure::Missing, Figure::Ready);
                }
                let shows: Vec<String> = self
                    .reading
                    .reader
                    .pages
                    .iter()
                    .filter(|(_, page)| {
                        matches!(&page.value, Some(Some(doc)) if doc.figures.contains(&src))
                    })
                    .map(|(id, _)| id.clone())
                    .collect();
                Task::batch(shows.iter().map(|id| self.refresh_kept(id)))
            }
            Msg::CopyLink => match self.reading.history.current() {
                Place::Page(id) => self
                    .wiki
                    .as_ref()
                    .and_then(|client| client.page_url(id))
                    .map_or_else(Task::none, iced::clipboard::write),
                _ => Task::none(),
            },
            Msg::Save => match self.reading.history.current().clone() {
                // Not before the folder was read: the list would lose it.
                Place::Page(id)
                    if self.reading.saved.entries.is_some() && !self.reading.saved.full() =>
                {
                    self.keep_page(&id)
                }
                _ => Task::none(),
            },
            Msg::Unsave(id) => {
                let change = self.reading.saved.remove(&id);
                self.write_saved(change)
            }
            Msg::SavedList(entries) => {
                self.reading.saved.listed(entries);
                // The page on screen may be one of them: its copy is read,
                // or made anew when the site answered first.
                let refreshed = match self.reading.history.current().clone() {
                    Place::Page(id) => self.refresh_kept(&id),
                    _ => Task::none(),
                };
                Task::batch([self.load_saved(), refreshed])
            }
            Msg::SavedWritten(written) => {
                self.reading.saved.failed = !written;
                Task::none()
            }
            Msg::Kept(id, opened) => {
                let Some(opened) = opened else {
                    return Task::none();
                };
                self.reading.reader.kept(&id, opened);
                if *self.reading.history.current() == Place::Page(id) {
                    self.settle_page()
                } else {
                    Task::none()
                }
            }
            Msg::Again => {
                // The lists of the screen, or the search that failed.
                let search = match self.reading.history.current() {
                    Place::Search => self.reading.search.at_once(),
                    _ => None,
                };
                match search {
                    Some((asked, query)) => self.search(asked, query),
                    None => self.load_read(),
                }
            }
            Msg::Subjects(result) => {
                self.reading.subjects.arrived(result, now);
                Task::none()
            }
            Msg::Popular(result) => {
                self.reading.popular.arrived(result, now);
                Task::none()
            }
            Msg::Outline(slug, result) => {
                if let Some(outline) = self.reading.outlines.get_mut(&slug) {
                    outline.arrived(result, now);
                }
                Task::none()
            }
            Msg::Found(asked, result) => {
                self.reading.search.arrived(asked, result);
                Task::none()
            }
            Msg::Browser(unopened) => {
                self.reading.unopened = unopened;
                Task::none()
            }
        }
    }

    /// The person came to a Read screen: it is shown, its lists are asked
    /// for when they are due, and the search field takes the keyboard.
    fn arrive(&mut self) -> Task<Message> {
        self.reading.unopened = None;
        self.reading.reader.outside = None;
        let mut tasks = vec![
            self.choose_group(Group::Read),
            self.load_read(),
            self.settle_page(),
        ];
        if *self.reading.history.current() == Place::Search && self.window_open {
            tasks.push(iced::widget::operation::focus(wiki::search::FIELD));
        }
        Task::batch(tasks)
    }

    /// The person opened a page of the wiki: it is read in the window,
    /// from its top or from the heading `anchor`. What is no page id
    /// opens nothing.
    fn read_page(&mut self, id: String, anchor: Option<String>) -> Task<Message> {
        if !naturae_wiki::api::valid_id(&id) {
            return Task::none();
        }
        if let Some(doc) = self.reading.reader.doc_mut(&id) {
            doc.offset = 0.0;
        }
        self.reading.reader.anchor = anchor;
        self.reading.history.go(Place::Page(id));
        self.arrive()
    }

    /// Puts the page on screen where it is to be read: at the heading
    /// asked for, or where the person left it. Nothing while the page is
    /// awaited. (A picture scrolls once everything is there.)
    fn settle_page(&mut self) -> Task<Message> {
        let Place::Page(id) = self.reading.history.current() else {
            return Task::none();
        };
        let Some(doc) = self.reading.reader.doc(id) else {
            return Task::none();
        };
        if self.screenshot.is_some() {
            return Task::none();
        }
        let offset = doc.offset;
        match self.reading.reader.anchor.take() {
            Some(anchor) => wiki::page::scroll_to_anchor(&anchor),
            None => wiki::page::scroll_to(offset),
        }
    }

    /// Asks the site for the lists of the Read screen the person is on:
    /// those never had, those that failed, and those older than a minute.
    /// Nothing without a window, nothing while the window is on computing.
    /// A page is asked for when the person is on it, and only then (plan,
    /// decision W11).
    fn load_read(&mut self) -> Task<Message> {
        if !self.window_open || self.group != Group::Read {
            return Task::none();
        }
        let saved = self.load_saved();
        let Some(client) = self.wiki.clone() else {
            return saved;
        };
        let now = (self.outside.now)();
        let read = |msg: wiki::Msg| Message::Read(msg);
        let mut tasks = vec![saved];
        match self.reading.history.current().clone() {
            Place::Home => {
                if self.reading.subjects.start(now) {
                    let client = Arc::clone(&client);
                    tasks.push(Task::perform(
                        runner::blocking(move || {
                            client
                                .subjects()
                                .map(|answer| answer.subjects)
                                .map_err(Failure::from)
                        }),
                        move |result| read(wiki::Msg::Subjects(result)),
                    ));
                }
                if self.reading.popular.start(now) {
                    tasks.push(Task::perform(
                        runner::blocking(move || match client.popular(None) {
                            Ok(Some(pages)) => Ok(pages),
                            // A site without the list is not this site.
                            Ok(None) => Err(Failure::Other),
                            Err(why) => Err(Failure::from(why)),
                        }),
                        move |result| read(wiki::Msg::Popular(result)),
                    ));
                }
            }
            Place::Subject(slug) => {
                if self
                    .reading
                    .outlines
                    .entry(slug.clone())
                    .or_default()
                    .start(now)
                {
                    let asked = slug.clone();
                    tasks.push(Task::perform(
                        runner::blocking(move || client.subject(&asked).map_err(Failure::from)),
                        move |result| read(wiki::Msg::Outline(slug.clone(), result)),
                    ));
                }
            }
            Place::Page(id) => {
                if self
                    .reading
                    .reader
                    .pages
                    .entry(id.clone())
                    .or_default()
                    .start(now)
                {
                    let asked = id.clone();
                    tasks.push(Task::perform(
                        // Reading and typesetting what the site sent: a
                        // panic there is a page that could not be read.
                        runner::guarded(move || wiki::page::fetch(&client, &asked)),
                        move |result| {
                            let result = result.unwrap_or(Err(Failure::Other));
                            read(wiki::Msg::Page(id.clone(), result))
                        },
                    ));
                }
            }
            Place::Search | Place::Saved => {}
        }
        Task::batch(tasks)
    }

    /// Reads what is kept on this computer: the list of the saved pages,
    /// once, and the page on screen when it is one of them and is not in
    /// hand. No network.
    fn load_saved(&mut self) -> Task<Message> {
        let Some(dir) = self.app_dir.clone() else {
            // Nowhere to keep a page (a picture): the list is as it is.
            return Task::none();
        };
        let mut tasks = Vec::new();
        let place = self.reading.history.current().clone();
        if self.reading.saved.entries.is_none()
            && !self.reading.saved.loading
            && matches!(place, Place::Saved | Place::Page(_))
        {
            self.reading.saved.loading = true;
            let dir = dir.clone();
            tasks.push(Task::perform(
                runner::blocking(move || wiki::saved::list(&dir)),
                |entries| Message::Read(wiki::Msg::SavedList(entries)),
            ));
        }
        if let Place::Page(id) = place
            && self.reading.saved.has(&id)
            && self.reading.reader.doc(&id).is_none()
        {
            let asked = id.clone();
            tasks.push(Task::perform(
                runner::guarded(move || wiki::saved::open(&dir, &asked)),
                move |opened| Message::Read(wiki::Msg::Kept(id.clone(), opened.flatten())),
            ));
        }
        Task::batch(tasks)
    }

    /// Writes a change of the saved pages, off the window's thread.
    fn write_saved(&mut self, change: wiki::saved::Change) -> Task<Message> {
        let Some(dir) = self.app_dir.clone() else {
            return Task::none();
        };
        Task::perform(
            self.writes.run(move || match change.apply(&dir) {
                Ok(()) => true,
                Err(why) => {
                    eprintln!("the saved pages could not be written: {why}");
                    false
                }
            }),
            |written| Message::Read(wiki::Msg::SavedWritten(written)),
        )
    }

    /// Keeps the page opened as `id` as it is in hand now.
    fn keep_page(&mut self, id: &str) -> Task<Message> {
        match wiki::saved::Kept::of(&self.reading.reader, id, now()) {
            Some(kept) => {
                let change = self.reading.saved.keep(kept);
                self.write_saved(change)
            }
            None => Task::none(),
        }
    }

    /// A page that is saved was read anew: once it is here and no figure of
    /// it is awaited, it takes the place of the copy.
    fn refresh_kept(&mut self, id: &str) -> Task<Message> {
        use wiki::page::Figure;
        let reader = &self.reading.reader;
        let Some(doc) = reader.doc(id) else {
            return Task::none();
        };
        let whole = !doc
            .figures
            .iter()
            .any(|src| matches!(reader.figures.get(src), Some(Figure::Loading)));
        if whole && self.reading.saved.has(&doc.page.id) {
            self.keep_page(id)
        } else {
            Task::none()
        }
    }

    /// Asks the site for the pages that match `query`: search number
    /// `asked`.
    fn search(&mut self, asked: u64, query: String) -> Task<Message> {
        let Some(client) = self.wiki.clone() else {
            self.reading.search.arrived(asked, Err(Failure::Other));
            return Task::none();
        };
        Task::perform(
            runner::blocking(move || {
                client
                    .search(&query, wiki::search::LIMIT)
                    .map(|found| found.results)
                    .map_err(Failure::from)
            }),
            move |result| Message::Read(wiki::Msg::Found(asked, result)),
        )
    }

    /// Opens a page of the wiki in the browser. Its address is the site's
    /// own and the page's id, never an address from an answer; what is no
    /// page id opens nothing.
    fn open_wiki_page(&mut self, id: &str) -> Task<Message> {
        match self.wiki.as_ref().and_then(|client| client.page_url(id)) {
            Some(url) => self.browse(url),
            None => Task::none(),
        }
    }

    /// Asks the browser for `url`; when it cannot open, the address is
    /// kept to show.
    fn browse(&mut self, url: String) -> Task<Message> {
        let opener = Arc::clone(&self.outside.opener);
        Task::perform(
            runner::blocking(move || match opener(&url) {
                Ok(()) => None,
                Err(_) => Some(url),
            }),
            |unopened| Message::Read(wiki::Msg::Browser(unopened)),
        )
    }

    /// Reads this computer's token off the window's thread.
    fn load_token(&self) -> Task<Message> {
        let Some(setup) = self.setup.clone() else {
            return Task::none();
        };
        Task::perform(runner::blocking(move || setup.load_token()), Message::Token)
    }

    /// The name of the first run's field: the one offered, until the
    /// person types another.
    fn offer_name(&mut self) {
        if self.name_typed {
            return;
        }
        if let (Some(name), Some(connecting)) = (&self.computer_name, &self.model.connecting)
            && connecting.name.is_empty()
        {
            let name = name.clone();
            self.model.set_name(&name);
        }
    }

    /// Asks the site for a code and waits for the owner, on a thread of
    /// its own. An earlier link is given up.
    fn start_link(&mut self) -> Task<Message> {
        let Some(setup) = self.setup.clone() else {
            return Task::none();
        };
        if self.model.connecting.is_none() || self.control.is_some() {
            return Task::none();
        }
        self.link_run += 1;
        let run = self.link_run;
        let label = self.model.name_to_send();
        self.model.code_asked();
        let (control, events) = runner::spawn_link(setup, label, self.outside.clone());
        self.linking = Some(control);
        Task::run(events, move |item| Message::Link(run, item))
    }

    /// Opens `url` in the browser, off the window's thread.
    fn open_page(&self, url: String) -> Task<Message> {
        let opener = Arc::clone(&self.outside.opener);
        Task::perform(
            runner::blocking(move || opener(&url).is_ok()),
            Message::PageOpened,
        )
    }

    /// Starts a run of the loop with the token read at start.
    fn start_loop(&mut self) -> Task<Message> {
        if self.control.is_some() {
            return Task::none();
        }
        let (Some(setup), Some(token)) = (self.setup.clone(), self.token.clone()) else {
            return Task::none();
        };
        self.linking = None;
        self.model.account_page_unopened = None;
        self.model.started(now());
        // A rule of when to work that holds: no star is asked for until
        // it no longer does (so too at start-up and after a sleep).
        let holding = self.rules_holding();
        if let Some(reason) = self.set_aside.first(&holding) {
            self.model.rule_holds(reason);
            return Task::batch([self.ask_me(), self.load_explain()]);
        }
        // At today's download limit no star is asked for: the work waits
        // for midnight, or for another limit.
        if let (Some(cap), Some(cap_mb)) =
            (self.settings.daily_cap_bytes(), self.settings.daily_cap_mb)
            && self.downloaded_today() >= cap
        {
            self.model.limit_reached(cap_mb);
            return Task::batch([self.ask_me(), self.load_explain()]);
        }
        self.run += 1;
        let run = self.run;
        let share = runner::Share::of(&self.settings, self.cores);
        let (control, events) = runner::spawn_loop(move || setup.parts(token, share));
        self.shutdown.watch(Some(control.clone()));
        self.control = Some(control);
        Task::batch([
            Task::run(events, move |item| Message::Loop(run, item)),
            self.ask_me(),
            // Now is a connected screen from here on: its card may be asked.
            self.load_explain(),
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

    /// Asks the site what became of the stars this computer sent, after
    /// each answer about the account; not in the demo, and not from a site
    /// without the call.
    fn ask_standings(&mut self) -> Task<Message> {
        let (Some(setup), Some(token)) = (&self.setup, &self.token) else {
            return Task::none();
        };
        if self.model.demo || self.standings_off || self.standings_asked {
            return Task::none();
        }
        let ids = self.history.standings_due(OffsetDateTime::now_utc());
        if ids.is_empty() {
            return Task::none();
        }
        self.standings_asked = true;
        Task::perform(
            runner::fetch_standings(setup.server.clone(), token.clone(), ids),
            Message::Standings,
        )
    }

    /// Asks the site for the account's computers: with each answer about
    /// the account, and when This computer is opened. Not in the demo, and
    /// not from a site without the call.
    fn ask_devices(&mut self) -> Task<Message> {
        let (Some(setup), Some(token)) = (&self.setup, &self.token) else {
            return Task::none();
        };
        if self.model.demo || self.devices_off || self.devices_asked {
            return Task::none();
        }
        self.devices_asked = true;
        Task::perform(
            runner::fetch_devices(setup.server.clone(), token.clone()),
            Message::Devices,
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

    /// Quit, from the window, the panel, the icon's menu or a signal: the
    /// loop is stopped as Pause stops it and waited for a moment, the
    /// writes to the app's folder are waited for, and the program ends.
    fn quit(&mut self) -> Task<Message> {
        self.quitting = true;
        self.linking = None;
        self.shutdown.run();
        iced::exit()
    }

    /// The main window, while it is open.
    pub fn main_window(&self) -> Option<window::Id> {
        self.main
    }

    /// The panel under the icon, while it is open.
    pub fn panel_window(&self) -> Option<window::Id> {
        self.panel
    }

    /// Whether `window` is to be drawn as the panel.
    pub fn is_panel(&self, window: window::Id) -> bool {
        self.panel_picture || self.panel == Some(window)
    }

    /// Whether the panel tells that the app keeps working behind its icon.
    pub fn panel_notice(&self) -> bool {
        self.panel_notice
    }

    /// Whether the window asks if the app is to go on with no icon (D23).
    pub fn leaving(&self) -> bool {
        self.leaving
    }

    /// Whether no thread of the loop is running.
    pub fn loop_done(&self) -> bool {
        self.control.as_ref().is_none_or(Control::is_done)
    }

    /// What every way out does to the work.
    pub fn shutdown(&self) -> &runner::Shutdown {
        &self.shutdown
    }

    /// What the icon shows now, and the lines of its menu.
    pub fn tray_look(&self) -> (tray::Look, tray::Lines) {
        (tray::look(&self.model.status), tray::lines(&self.model))
    }

    /// Whether the app lives behind an icon (made, or taken to be there).
    pub fn has_tray(&self) -> bool {
        matches!(self.tray, Tray::There(_))
    }

    /// Whether an icon made by this app is in the menu bar or the tray.
    fn has_icon(&self) -> bool {
        matches!(self.tray, Tray::There(Some(_)))
    }

    /// The icon and its menu follow the model.
    fn sync_tray(&mut self) {
        let step = self.tray_step;
        if let Tray::There(Some(handle)) = &mut self.tray {
            handle.show(
                tray::look(&self.model.status),
                step,
                &tray::lines(&self.model),
            );
        }
    }

    /// This computer's "start at login", for the screens.
    pub fn login(&self) -> &Login {
        &self.login
    }

    /// Whether the app starts at login, as last read back from the system.
    pub fn starts_at_login(&self) -> bool {
        self.login_on
    }

    /// What the start at login on this computer names, when it is not
    /// this program.
    pub fn login_names_other(&self) -> Option<&str> {
        self.login_other.as_deref()
    }

    /// Why the last change of the start at login did not work.
    pub fn login_failure(&self) -> Option<&str> {
        self.login_failed.as_deref()
    }

    /// Asks the system, then shows what the system says.
    fn set_login_item(&mut self, on: bool) {
        self.login_failed = self.login.set(on).err();
        self.login_on = self.login.enabled();
        self.login_other = self.login.names_other();
    }

    /// Shows the main window: opens it, or brings it to the front.
    fn show_window(&mut self) -> Task<Message> {
        self.leaving = false;
        let mut tasks = vec![self.close_panel()];
        match self.main {
            Some(id) => {
                tasks.push(window::minimize(id, false));
                tasks.push(window::gain_focus(id));
            }
            None => {
                let (id, open) = window::open(window_settings());
                self.main = Some(id);
                tasks.push(open.map(Message::Opened));
            }
        }
        if self.has_icon() {
            // The Dock icon comes back with the window.
            background::dock(true);
            background::activate();
        }
        Task::batch(tasks)
    }

    /// Closes the main window and leaves the work as it is.
    fn close_main(&mut self, id: window::Id) -> Task<Message> {
        self.main = None;
        self.window_open = false;
        self.leaving = false;
        let mut tasks = vec![window::close(id)];
        if self.has_icon() {
            // Before the panel below: losing the Dock icon takes the
            // keyboard from the app's windows.
            background::dock(false);
        }
        if !self.settings.background_told && matches!(self.tray, Tray::There(_)) {
            // The first time, the panel comes down from the icon and says
            // where the app went.
            self.settings.background_told = true;
            tasks.push(self.save_settings());
            if tray::can_place_panel() {
                let spot = match &self.tray {
                    Tray::There(Some(handle)) => handle.spot(None),
                    _ => None,
                };
                tasks.push(self.open_panel(spot, true));
            }
        }
        Task::batch(tasks)
    }

    fn open_panel(&mut self, spot: Option<tray::Spot>, notice: bool) -> Task<Message> {
        let close = self.close_panel();
        let position = spot.map_or(window::Position::Default, |spot| {
            window::Position::Specific(tray::place(spot, tray::panel_size(notice)))
        });
        let (id, open) = window::open(panel_settings(position, notice));
        self.panel = Some(id);
        self.panel_focused = false;
        self.panel_notice = notice;
        self.panel_caches.clear();
        if self.has_icon() {
            background::activate();
        }
        Task::batch([close, open.map(Message::PanelOpened)])
    }

    fn close_panel(&mut self) -> Task<Message> {
        self.panel_notice = false;
        match self.panel.take() {
            Some(id) => window::close(id),
            None => Task::none(),
        }
    }

    /// The icon was clicked, or its menu used.
    fn tray_event(&mut self, event: tray::Event) -> Task<Message> {
        match event {
            tray::Event::Click(_) if self.panel.is_some() => self.close_panel(),
            // Where a program cannot place its windows, the window itself.
            tray::Event::Click(_) if !tray::can_place_panel() => self.show_window(),
            tray::Event::Click(click) => {
                let spot = match &self.tray {
                    Tray::There(Some(handle)) => handle.spot(Some(&click)),
                    _ => Some(click.spot(1.0, None)),
                };
                self.open_panel(spot, false)
            }
            // The menu was drawn for a state that may have passed.
            tray::Event::Toggle if tray::toggles(&self.model.status) => {
                self.handle(Message::TogglePause)
            }
            tray::Event::Toggle => Task::none(),
            tray::Event::Open => self.show_window(),
            tray::Event::Quit => self.quit(),
        }
    }

    /// The steps of the rehearsal whose time has come.
    fn rehearse(&mut self) -> Task<Message> {
        let at = self.launched.elapsed().as_secs();
        let due: Vec<Rehearse> = self
            .rehearsal
            .iter()
            .filter(|(when, _)| *when <= at)
            .map(|(_, step)| *step)
            .collect();
        self.rehearsal.retain(|(when, _)| *when > at);
        let mut tasks = Vec::new();
        for step in due {
            let wake = |event| Message::Wake(Wake::Tray(event));
            let click = match &self.tray {
                Tray::There(Some(handle)) => handle.where_now().unwrap_or_default(),
                _ => tray::Click::default(),
            };
            let message = match step {
                Rehearse::Close => self.main.map(Message::CloseRequested),
                Rehearse::Click => Some(wake(tray::Event::Click(click))),
                Rehearse::Toggle => Some(wake(tray::Event::Toggle)),
                Rehearse::Show => Some(Message::Wake(Wake::Show)),
                Rehearse::Quit => Some(wake(tray::Event::Quit)),
                Rehearse::Terminate => {
                    background::terminate_soon();
                    None
                }
            };
            eprintln!("rehearsal at {at} s, before {step:?}: {}", self.told());
            if matches!(step, Rehearse::Click) {
                eprintln!("rehearsal: the icon is at {click:?}");
            }
            if let Some(message) = message {
                tasks.push(self.handle(message));
            }
            eprintln!("rehearsal at {at} s, after {step:?}: {}", self.told());
        }
        Task::batch(tasks)
    }

    /// The state in one line, for a rehearsal.
    fn told(&self) -> String {
        let (look, lines) = self.tray_look();
        format!(
            "status {:?}, today {:?}, loop running {}, window {}, panel {}{}, icon {:?} (made {}), \
             menu {:?}",
            text::pill(&self.model.status),
            self.model.today(),
            self.is_working(),
            if self.main.is_some() {
                "open"
            } else {
                "closed"
            },
            if self.panel.is_some() {
                "open"
            } else {
                "closed"
            },
            if self.panel_notice {
                " with the notice"
            } else {
                ""
            },
            look,
            self.has_icon(),
            lines.toggle,
        )
    }

    /// A frame of a tour: waits for the work, then counts the frames of
    /// the screen to draw before its picture.
    fn tour_frame(&mut self) -> Task<Message> {
        let sent = self.history.records().filter(|r| r.is_sent()).count();
        let signal = self.history.sent_signals().next().is_some();
        let card = !self.explain.links().is_empty();
        let Some(tour) = &mut self.tour else {
            return Task::none();
        };
        if tour.step.is_none() {
            let waited = tour.started.elapsed();
            let filled = sent >= TOUR_STARS && card && (signal || waited >= TOUR_SIGNAL_WAIT);
            if !filled && waited < TOUR_LIMIT {
                return Task::none();
            }
            tour.step = Some(0);
            tour.frames = 0;
            self.group = Group::Compute;
            self.screen = TOUR[0].1;
            return Task::none();
        }
        tour.frames += 1;
        if tour.frames == 2 * SCREENSHOT_AFTER_FRAMES {
            return window::latest()
                .and_then(window::screenshot)
                .map(Message::Shot);
        }
        Task::none()
    }

    /// A picture of a tour came: it is saved, and the next screen shown.
    fn tour_shot(&mut self, shot: &Screenshot) -> Task<Message> {
        let Some(tour) = &mut self.tour else {
            return Task::none();
        };
        let step = tour.step.unwrap_or(0);
        let mut name = tour.prefix.clone().into_os_string();
        name.push(format!("-{}.png", TOUR[step].0));
        let path = PathBuf::from(name);
        match save_png(&path, shot) {
            Ok(()) => eprintln!("saved {}", path.display()),
            Err(e) => eprintln!("could not save {}: {e}", path.display()),
        }
        let Some((_, screen, open)) = TOUR.get(step + 1).copied() else {
            return self.quit();
        };
        tour.step = Some(step + 1);
        tour.frames = 0;
        self.screen = screen;
        // The newest sent star with a signal, or the newest sent one.
        self.star_open = open
            .then(|| {
                let sent = || self.history.records().filter(|r| r.is_sent());
                sent()
                    .find(|r| r.periodic().next().is_some())
                    .or_else(|| sent().next())
                    .map(|r| r.id)
            })
            .flatten();
        self.star_sector = None;
        Task::none()
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        self.sync_caches();
        self.sync_tray();
        task
    }

    /// Clears the chart caches when what they hold is no longer on screen.
    fn sync_caches(&mut self) {
        let drawn = match (self.group, self.screen) {
            (Group::Compute, Screen::Stars) => self
                .star_open
                .map(|id| (Screen::Stars, id, self.star_sector, true)),
            _ => self.model.shown().map(|star| {
                (
                    Screen::Now,
                    star.id,
                    self.model.sector_shown(),
                    matches!(star.curves, Curves::Ready(_)),
                )
            }),
        };
        if drawn != self.drawn {
            self.drawn = drawn;
            self.caches.clear();
            self.panel_caches.clear();
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Opened(_) => {
                // A person can see the window: the Read screen it is on,
                // if it is on one, gets its lists.
                self.window_open = true;
                let mut tasks = vec![self.load_read(), self.load_explain()];
                // A picture of a search starts it without the wait.
                if self.screenshot.is_some()
                    && self.wiki.is_some()
                    && let Some((asked, query)) = self.reading.search.at_once()
                {
                    tasks.push(self.search(asked, query));
                }
                return Task::batch(tasks);
            }
            Message::Token(Ok(Some(token))) => {
                // At start, a computer that is connected works at once.
                // During the first run the token is read only after
                // "Start working".
                self.token = Some(token);
                self.decide_group(true);
                return Task::batch([self.start_loop(), self.load_read()]);
            }
            Message::Token(Ok(None)) => {
                self.token = None;
                self.model.not_connected();
                self.offer_name();
                self.decide_group(false);
                return self.load_read();
            }
            Message::Token(Err(why)) => {
                self.decide_group(true);
                self.model.connecting = None;
                self.model.status = Status::Error(format!("reading the token: {why}"));
            }
            Message::ComputerName(name) => {
                self.computer_name = Some(name);
                self.offer_name();
            }
            Message::NameChanged(name) => {
                self.name_typed = true;
                self.model.set_name(&name);
            }
            Message::Connect => {
                // From the welcome or from a failure; not over a code that
                // still waits, and not once connected.
                let from = self.model.connecting.as_ref().map(|c| &c.stage);
                if matches!(from, Some(FirstRun::Welcome | FirstRun::Failed(_))) {
                    return self.start_link();
                }
            }
            Message::Link(run, item) => {
                if run != self.link_run || self.linking.is_none() {
                    return Task::none();
                }
                match item {
                    FromLink::Code {
                        user_code,
                        page,
                        page_with_code,
                        expires_in,
                    } => {
                        self.model
                            .code_arrived(user_code, page, page_with_code, expires_in, now())
                    }
                    FromLink::BrowserFailed => self.model.browser_failed(),
                    FromLink::Linked { label } => {
                        self.linking = None;
                        self.model.connected(Some(label));
                    }
                    FromLink::AlreadyLinked => {
                        self.linking = None;
                        self.model.connected(None);
                    }
                    FromLink::UpdateNeeded(text) => {
                        self.linking = None;
                        self.model.link_needs_update(text);
                    }
                    FromLink::Failed(failure) => {
                        self.linking = None;
                        self.model.link_failed(failure);
                    }
                }
            }
            Message::CancelLink => {
                self.linking = None;
                self.model.link_cancelled();
            }
            Message::OpenLinkPage => {
                if let Some(FirstRun::Code(code)) = self.model.connecting.as_ref().map(|c| &c.stage)
                {
                    return self.open_page(code.page_with_code.clone());
                }
            }
            Message::OpenAccountPage => {
                if let Some(setup) = &self.setup {
                    let page = setup.account_page();
                    if self.model.connecting.is_some() {
                        return self.open_page(page);
                    }
                    // From Now: when the browser cannot be opened, the
                    // address is said there.
                    self.model.account_page_unopened = None;
                    let opener = Arc::clone(&self.outside.opener);
                    return Task::perform(
                        runner::blocking(move || match opener(&page) {
                            Ok(()) => None,
                            Err(_) => Some(page),
                        }),
                        Message::AccountPage,
                    );
                }
            }
            Message::AccountPage(unopened) => self.model.account_page_unopened = unopened,
            Message::PageOpened(opened) => {
                if !opened {
                    self.model.browser_failed();
                }
            }
            Message::StartAtLogin(on) => {
                // The box of the first run: only a wish until "Start
                // working", and never one in a build that cannot keep it.
                self.model
                    .set_start_at_login(on && self.login.may_turn_on());
            }
            Message::LoginItem(on) => self.set_login_item(on),
            Message::StartWorking => {
                // Only from "connected": the token saved by the link (or by
                // the command line) is read, and the work starts with it.
                let done = matches!(
                    self.model.connecting.as_ref().map(|c| &c.stage),
                    Some(FirstRun::Done { .. })
                );
                if done && self.control.is_none() {
                    if self
                        .model
                        .connecting
                        .as_ref()
                        .is_some_and(|c| c.start_at_login)
                    {
                        self.set_login_item(true);
                    }
                    return self.load_token();
                }
            }
            Message::ConnectAgain => {
                if self.model.status == Status::Disconnected
                    && self.control.is_none()
                    && let Some(setup) = self.setup.clone()
                {
                    // The dead token goes first (as `unlink --local`): with
                    // it here, a new link would stop at "already connected".
                    self.token = None;
                    self.me_asked = None;
                    self.model.connect_again();
                    self.offer_name();
                    return Task::perform(
                        runner::blocking(move || setup.forget_token()),
                        Message::Forgot,
                    );
                }
            }
            Message::Forgot(Ok(())) => {
                if matches!(
                    self.model.connecting.as_ref().map(|c| &c.stage),
                    Some(FirstRun::Asking)
                ) && self.linking.is_none()
                {
                    return self.start_link();
                }
            }
            Message::Forgot(Err(why)) => {
                self.model.link_failed(LinkFailure::Other(format!(
                    "the old connection could not be removed from this computer: {why}"
                )));
            }
            Message::Loop(run, item) => {
                if run != self.run {
                    return Task::none();
                }
                match item {
                    FromLoop::Event(event) => {
                        let sent = matches!(event, Event::Sent { .. });
                        // A star went through: the next overrun is a new one.
                        self.overrun_restarted &= !sent;
                        let no_star = matches!(event, Event::NoStar { ending: false, .. });
                        let at = now();
                        self.history.note(&event, at);
                        self.model.apply(&event, at);
                        // A download may have reached today's limit.
                        let mut tasks = vec![self.check_cap()];
                        self.no_star_since_me |= no_star;
                        self.sent_since_me |= sent;
                        if (no_star || sent) && self.me_due() {
                            tasks.push(self.ask_me());
                        }
                        if let Event::Downloaded { id, files, .. } = event {
                            // Read off the window's thread: tens of
                            // milliseconds per sector.
                            tasks.push(Task::perform(read_curves(files), move |curves| {
                                Message::Curves(id, curves)
                            }));
                        }
                        return Task::batch(tasks);
                    }
                    FromLoop::Ended(result) => {
                        self.control = None;
                        self.shutdown.watch(None);
                        let stopped = result.is_ok();
                        // An analysis past its time limit: a clock that
                        // counted a sleep can cause it, so the loop is
                        // started again, once (plan, "Sleep").
                        let overran = result.as_ref().is_err_and(|error| {
                            matches!(&**error, LoopError::Other(error)
                                if error.downcast_ref::<AnalysisOverrun>().is_some())
                        });
                        self.model.loop_ended(&result);
                        if self.quitting {
                            return iced::exit();
                        }
                        let restart = std::mem::take(&mut self.restart);
                        if self.disconnect == Some(Disconnect::Stopping) {
                            return self.unlink();
                        }
                        // Stopped only to work under other settings.
                        if restart && stopped {
                            return self.start_loop();
                        }
                        if overran && !std::mem::replace(&mut self.overrun_restarted, true) {
                            return self.start_loop();
                        }
                        // The rule that asked may be over already.
                        if matches!(self.model.status, Status::Rule(_)) {
                            return self.check_rules();
                        }
                    }
                }
            }
            Message::Me(Ok(me)) => {
                self.model.me_arrived(me);
                return Task::batch([self.ask_standings(), self.ask_devices()]);
            }
            Message::Devices(answer) => {
                self.devices_asked = false;
                match answer {
                    Ok(devices) => self.model.devices = Some(devices),
                    Err(runner::CallFailure::Unsupported) => self.devices_off = true,
                    Err(_) => {}
                }
            }
            Message::Standings(answer) => {
                self.standings_asked = false;
                match answer {
                    Ok(standings) => self.history.set_standings(&standings),
                    Err(runner::CallFailure::Unsupported) => self.standings_off = true,
                    Err(_) => {}
                }
            }
            Message::Me(Err(MeFailure::Offline)) => self.model.me_failed_offline(),
            Message::Me(Err(MeFailure::Refused)) => {}
            Message::Curves(id, curves) => {
                self.history.curves(id, &curves);
                self.model.curves_ready(id, curves);
            }
            Message::LookFilled(id, look) => {
                if let Some(look) = look {
                    self.history.set_look(id, look);
                }
                if let Some(next) = self.looks_to_fill.pop_front() {
                    return fill_look(next);
                }
            }
            Message::ShowSector(sector) => self.model.show_sector(sector),
            Message::ShowMore => self.rows_shown = self.rows_shown.saturating_add(ROWS),
            Message::OpenStar(id) => {
                if self.history.get(id).is_some() {
                    self.star_open = Some(id);
                    self.star_sector = None;
                    self.star_from = Screen::Stars;
                }
            }
            Message::OpenStarFrom(id, from) => {
                if self.history.get(id).is_some() {
                    self.screen = Screen::Stars;
                    self.star_open = Some(id);
                    self.star_sector = None;
                    self.star_from = from;
                }
            }
            Message::CloseStar => {
                self.star_open = None;
                self.screen = self.star_from;
                self.star_from = Screen::Stars;
            }
            Message::ShowStarSector(sector) => self.star_sector = Some(sector),
            Message::Tick => {
                self.model.tick(now());
                // After midnight the daily limit starts again.
                let mut tasks = vec![self.load_explain(), self.check_cap(), self.check_rules()];
                if self.me_due() {
                    tasks.push(self.ask_me());
                }
                return Task::batch(tasks);
            }
            Message::TogglePause => {
                if self.model.status.is_running() {
                    if let Some(control) = &self.control {
                        control.stop();
                        self.restart = false;
                        self.model.pause_asked();
                    }
                } else if self.control.is_none() {
                    // Resume sets aside the rules that hold now, each
                    // until its own state changes.
                    let holding = self.rules_holding();
                    self.set_aside.resume(&holding);
                    return self.start_loop();
                }
            }
            Message::Nav(screen) => {
                self.screen = screen;
                // The entry of the side bar is the list, not a star of it.
                self.star_open = None;
                self.rows_shown = ROWS;
                let group = self.choose_group(Group::Compute);
                let measure = match screen {
                    Screen::Computer => Task::batch([self.measure(), self.ask_devices()]),
                    _ => Task::none(),
                };
                return Task::batch([group, self.load_explain(), measure]);
            }
            Message::Read(msg) => return self.read(msg),
            Message::Explained(result) => {
                let at = now();
                let wrote = self.explain.arrived(result, (self.outside.now)());
                if let (Some(pages), Some(dir)) = (wrote, self.app_dir.clone()) {
                    let pages = pages.to_vec();
                    return Task::perform(
                        self.writes.run(move || {
                            wiki::explain::save(&dir, &pages, at).map_err(|e| e.to_string())
                        }),
                        Message::SettingsSaved,
                    );
                }
            }
            Message::SettingsSaved(Ok(())) => {}
            Message::SettingsSaved(Err(why)) => {
                // Not worth a screen: the window opens where it would at
                // a first run.
                eprintln!("the settings could not be written: {why}");
            }
            Message::SetMode(mode) => {
                self.mode_chosen = true;
                self.set_mode(mode);
                // The same choice as the palette of "This computer".
                let appearance = match mode {
                    Mode::Night => Appearance::Night,
                    Mode::Day => Appearance::Day,
                };
                if self.settings.appearance != appearance {
                    self.settings.appearance = appearance;
                    return self.save_settings();
                }
            }
            Message::SetLayout(layout) => {
                self.settings.layout = layout;
                return self.save_settings();
            }
            Message::SetLargerText(on) => {
                self.settings.larger_text = on;
                return self.save_settings();
            }
            Message::SetReduceMotion(on) => {
                self.settings.reduce_motion = on;
                if !self.mark_fixed {
                    self.mark_clock = if on || self.system_calm {
                        mark::Clock::Calm {
                            start: self.launched,
                        }
                    } else {
                        mark::Clock::Running {
                            start: self.launched,
                        }
                    };
                }
                return self.save_settings();
            }
            Message::Key(window, key, modifiers) => {
                return self.key(window, &key, modifiers);
            }
            Message::SetAppearance(appearance) => {
                self.settings.appearance = appearance;
                let save = self.save_settings();
                match appearance {
                    Appearance::System => {
                        self.mode_chosen = false;
                        return Task::batch([save, system::theme().map(Message::SystemMode)]);
                    }
                    Appearance::Night => self.set_mode(Mode::Night),
                    Appearance::Day => self.set_mode(Mode::Day),
                }
                self.mode_chosen = true;
                return save;
            }
            Message::SetJobs(jobs) => {
                let jobs = jobs.clamp(1, settings::max_jobs(self.cores));
                if jobs != self.settings.jobs_on(self.cores) {
                    self.settings.jobs = jobs;
                    self.restart_loop();
                    return self.save_settings();
                }
            }
            Message::SetRate(mbps) => {
                if mbps.is_finite() && mbps >= 0.1 && self.settings.max_mbps != Some(mbps) {
                    self.settings.max_mbps = Some(mbps);
                    self.restart_loop();
                    return self.save_settings();
                }
            }
            Message::SetDailyCap(cap) => {
                if self.settings.daily_cap_mb != cap {
                    self.settings.daily_cap_mb = cap.map(|mb| mb.max(1));
                    return Task::batch([self.save_settings(), self.check_cap()]);
                }
            }
            Message::SetRule(change) => {
                let mut rules = self.settings.rules;
                match change {
                    RuleChange::Battery(on) => rules.pause_on_battery = on,
                    RuleChange::Warm(on) => rules.pause_when_warm = on,
                    RuleChange::Idle(minutes) => {
                        rules.only_when_idle_minutes = minutes.map(|m| m.clamp(1, 24 * 60));
                    }
                    RuleChange::Between(hours) => {
                        rules.only_between =
                            hours.map(|(from, to)| (from % (24 * 60), to % (24 * 60)));
                    }
                }
                if rules != self.settings.rules {
                    self.settings.rules = rules;
                    return Task::batch([self.save_settings(), self.check_rules()]);
                }
            }
            Message::Disconnect => {
                let asked = matches!(self.disconnect, None | Some(Disconnect::Failed));
                if let (true, Some(setup), Some(_)) = (asked, &self.setup, &self.token) {
                    self.disconnect = Some(Disconnect::Asking {
                        waiting: setup.results_waiting(),
                    });
                }
            }
            Message::DisconnectCancel => {
                if matches!(
                    self.disconnect,
                    Some(Disconnect::Asking { .. } | Disconnect::Failed)
                ) {
                    self.disconnect = None;
                }
            }
            Message::DisconnectConfirm => {
                if matches!(self.disconnect, Some(Disconnect::Asking { .. })) {
                    // The loop first: it holds the work folder and sends
                    // with the token.
                    let Some(control) = &self.control else {
                        return self.unlink();
                    };
                    control.stop();
                    self.restart = false;
                    self.model.pause_asked();
                    self.disconnect = Some(Disconnect::Stopping);
                }
            }
            Message::Disconnected(Ok(())) => self.disconnected(),
            Message::ForgetHere => {
                // Only once the site did not confirm, and with no loop
                // running: the token is deleted on this computer alone (the
                // command line's `unlink --local`). The words beside the
                // button say that the computer stays listed on the account.
                if self.disconnect == Some(Disconnect::Failed)
                    && self.control.is_none()
                    && let Some(setup) = self.setup.clone()
                {
                    self.disconnect = Some(Disconnect::Forgetting);
                    return Task::perform(
                        runner::blocking(move || setup.forget_token()),
                        Message::ForgottenHere,
                    );
                }
            }
            Message::ForgottenHere(Ok(())) => {
                if self.disconnect == Some(Disconnect::Forgetting) {
                    self.disconnected();
                }
            }
            Message::ForgottenHere(Err(why)) => {
                eprintln!("the token could not be deleted from this computer: {why}");
                if self.disconnect == Some(Disconnect::Forgetting) {
                    self.disconnect = Some(Disconnect::Failed);
                }
            }
            Message::Disconnected(Err(why)) => {
                // The library's words are the command line's; the window
                // says its own.
                eprintln!("this computer was not disconnected: {why}");
                self.disconnect = Some(Disconnect::Failed);
            }
            Message::Folders(folders) => self.folders = folders,
            Message::ShowFolder(folder) => {
                if let Some(folder) = self.folders.get(folder)
                    && matches!(folder.size, computer::Size::Bytes(_))
                    && self.setup.is_some()
                {
                    let opener = Arc::clone(&self.outside.opener);
                    let path = folder.path.to_string_lossy().into_owned();
                    return Task::perform(
                        runner::blocking(move || opener(&path).is_ok()),
                        Message::FolderShown,
                    );
                }
            }
            Message::FolderShown(shown) => {
                if !shown {
                    eprintln!("the folder could not be shown");
                }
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
            Message::Started => {
                // The event loop runs and this is its main thread: the
                // icon can be made (see the top of tray.rs).
                background::hook_app(self.shutdown.clone());
                if matches!(self.tray, Tray::Pending) {
                    self.tray = match tray::create() {
                        Ok(handle) => Tray::There(Some(handle)),
                        Err(why) => {
                            eprintln!("no icon in the menu bar or the tray: {why}");
                            Tray::Absent
                        }
                    };
                }
                if self.main.is_none() {
                    // Started at login, without a window.
                    if self.has_icon() {
                        background::dock(false);
                    } else if matches!(self.tray, Tray::Absent) {
                        // No icon to ask at: the window, then.
                        return self.show_window();
                    }
                }
            }
            Message::Show => return self.show_window(),
            Message::Wake(wake) => {
                let task = match wake {
                    Wake::Show => self.show_window(),
                    Wake::Quit => self.quit(),
                    Wake::Tray(event) => self.tray_event(event),
                };
                if self.rehearsing {
                    eprintln!("rehearsal: after {wake:?} from outside: {}", self.told());
                }
                return task;
            }
            Message::PanelOpened(id) => {
                if self.panel == Some(id) {
                    return window::gain_focus(id);
                }
            }
            Message::Focus(id, focused) => {
                if self.rehearsing {
                    let which = if self.panel == Some(id) {
                        "the panel"
                    } else {
                        "the window"
                    };
                    eprintln!("rehearsal: {which} has the keyboard: {focused}");
                }
                if self.panel == Some(id) {
                    if focused {
                        self.panel_focused = true;
                    } else if self.panel_focused {
                        // A click anywhere else puts the panel away.
                        return self.close_panel();
                    }
                }
            }
            Message::TrayPulse => {
                self.tray_step = (self.tray_step + 1) % tray::PULSE_FRAMES;
            }
            Message::KeepWorking => {
                if let Some(id) = self.main {
                    return self.close_main(id);
                }
            }
            Message::StayOpen => self.leaving = false,
            Message::Rehearse => return self.rehearse(),
            Message::CloseRequested(id) if self.panel == Some(id) => return self.close_panel(),
            Message::CloseRequested(id) if self.main == Some(id) => match self.tray {
                // The first time, where no panel can come down from the
                // icon to say where the app goes, the window says it.
                Tray::There(_) if !self.settings.background_told && !tray::can_place_panel() => {
                    self.leaving = true;
                }
                // Behind its icon the app keeps working.
                Tray::There(_) => return self.close_main(id),
                // With no icon to come back by, the person chooses.
                Tray::Absent | Tray::Pending => self.leaving = true,
                Tray::Off => return self.quit(),
            },
            Message::CloseRequested(_) => {}
            Message::Quit => return self.quit(),
            Message::Frame if self.tour.is_some() => return self.tour_frame(),
            Message::Frame => {
                // A picture of the Read screens waits for the site's
                // answers (each request has its own time limit).
                if self.screenshot.is_some() && !(self.wiki.is_some() && self.reading.busy()) {
                    self.frames += 1;
                    // A picture of a page at one of its headings: it
                    // scrolls there once the page and its figures came.
                    if self.frames == 1
                        && let Some(anchor) = self.reading.reader.anchor.take()
                    {
                        return wiki::page::scroll_to_anchor(&anchor);
                    }
                    if self.frames == SCREENSHOT_AFTER_FRAMES {
                        return window::latest()
                            .and_then(window::screenshot)
                            .map(Message::Shot);
                    }
                }
            }
            Message::Shot(shot) if self.tour.is_some() => return self.tour_shot(&shot),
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
        if !matches!(self.tray, Tray::Off) {
            subs.push(Subscription::run(background::wakes).map(Message::Wake));
            subs.push(iced::event::listen_with(focus_of));
        }
        if self.has_icon() && tray::look(&self.model.status) == tray::Look::Working {
            // The pulse costs nothing in any other state.
            let frame = Duration::from_millis(1000 / u64::from(tray::PULSE_FPS));
            subs.push(iced::time::every(frame).map(|_| Message::TrayPulse));
        }
        if !self.rehearsal.is_empty() {
            subs.push(iced::time::every(REHEARSAL_CLOCK).map(|_| Message::Rehearse));
        }
        if self.tour.is_some() {
            subs.push(window::frames().map(|_| Message::Frame));
        }
        if self.screenshot.is_some() {
            // Count real frames before taking the picture.
            subs.push(window::frames().map(|_| Message::Frame));
        } else if !self.mark_sheet {
            // The clock of the screen: "searched 2 min ago", today's date,
            // the account's counts. While a newer finished star waits for
            // its turn (D3), a little more often. Nothing else ticks: the
            // brand mark paces its own redraws.
            // While a code is shown, its time left is counted by the second.
            let every = if self.model.code_time_left().is_some() {
                1
            } else if self.model.next.is_some() {
                5
            } else {
                30
            };
            subs.push(iced::time::every(Duration::from_secs(every)).map(|_| Message::Tick));
        }
        if !self.mode_chosen {
            subs.push(system::theme_changes().map(Message::SystemMode));
        }
        if self.screenshot.is_none() && !self.mark_sheet {
            subs.push(iced::event::listen_with(key_of));
        }
        if self.group == Group::Read && self.screenshot.is_none() && !self.mark_sheet {
            // Back and forward among the Read screens: Cmd/Ctrl-[ and ].
            subs.push(keyboard::listen().filter_map(history_key));
            if self.reading.search.waiting() {
                subs.push(
                    iced::time::every(SEARCH_CLOCK).map(|_| Message::Read(wiki::Msg::SearchTick)),
                );
            }
        }
        Subscription::batch(subs)
    }

    /// Nothing is painted behind what a window draws: the main window
    /// covers itself whole, and the panel's corners stay clear.
    pub fn style(&self, theme: &iced::Theme) -> theme::Style {
        theme::Style {
            background_color: iced::Color::TRANSPARENT,
            text_color: theme.palette().text,
        }
    }

    /// "Larger text": everything in the windows a quarter larger (iced
    /// follows the display's scale, not the system's text size).
    pub fn scale_factor(&self, _window: window::Id) -> f32 {
        if self.settings.larger_text && self.screenshot.is_none() {
            settings::LARGER_TEXT_SCALE
        } else {
            1.0
        }
    }

    /// Whether the mark is drawn without movement.
    pub fn calm(&self) -> bool {
        matches!(self.mark_clock, mark::Clock::Calm { .. })
    }

    /// A key no field took: a shortcut, or the keyboard's ring.
    fn key(
        &mut self,
        window: window::Id,
        key: &keyboard::Key,
        modifiers: keyboard::Modifiers,
    ) -> Task<Message> {
        use crate::keys::{self, Shortcut};
        let Some(shortcut) = keys::shortcut(key, modifiers) else {
            return Task::none();
        };
        let panel = self.is_panel(window);
        let ring = if panel { self.panel_ring } else { self.ring };
        let mut moved = ring;
        let task = match shortcut {
            // The screens are the window's: from the panel it is shown.
            Shortcut::Screen(screen) if panel => {
                Task::batch([self.show_window(), self.handle(Message::Nav(screen))])
            }
            Shortcut::Screen(screen) => self.handle(Message::Nav(screen)),
            // Where the state's button pauses or resumes, and nowhere
            // else: not while connecting, not over a page being read.
            Shortcut::Pause
                if self.model.connecting.is_none()
                    && tray::toggles(&self.model.status)
                    && (panel || self.group == Group::Compute) =>
            {
                self.handle(Message::TogglePause)
            }
            Shortcut::Pause => Task::none(),
            Shortcut::Escape if panel => self.close_panel(),
            Shortcut::Escape => {
                moved = None;
                Task::none()
            }
            Shortcut::Next | Shortcut::Previous => {
                moved = keys::step(ring, keys::count(panel), shortcut == Shortcut::Next);
                keys::bring_into_view()
            }
            Shortcut::Scroll(_) if panel => Task::none(),
            Shortcut::Scroll(how) => {
                let page = self.group == Group::Read
                    && matches!(self.reading.history.current(), Place::Page(_));
                let part = if page { wiki::page::SCROLL } else { keys::MAIN };
                keys::scroll(part, how)
            }
            Shortcut::Activate => match ring.and_then(|at| keys::action(panel, at)) {
                Some(message) => self.handle(message),
                None => Task::none(),
            },
        };
        if panel {
            self.panel_ring = moved;
        } else {
            self.ring = moved;
        }
        task
    }

    pub fn theme(&self, _window: window::Id) -> iced::Theme {
        match self.mode {
            Mode::Night => iced::Theme::Dark,
            Mode::Day => iced::Theme::Light,
        }
    }
}

/// A key pressed in a window that no field of it took.
fn key_of(event: iced::Event, status: iced::event::Status, id: window::Id) -> Option<Message> {
    match (event, status) {
        (
            iced::Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }),
            iced::event::Status::Ignored,
        ) => Some(Message::Key(id, key, modifiers)),
        _ => None,
    }
}

/// Cmd/Ctrl-[ is back and Cmd/Ctrl-] is forward, as in a browser.
fn history_key(event: keyboard::Event) -> Option<Message> {
    let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
        return None;
    };
    if !modifiers.command() || modifiers.alt() {
        return None;
    }
    match key.as_ref() {
        keyboard::Key::Character("[") => Some(Message::Read(wiki::Msg::Back)),
        keyboard::Key::Character("]") => Some(Message::Read(wiki::Msg::Forward)),
        _ => None,
    }
}

/// Reads the primary header of one sector's file of an older star, from
/// the public TESS archive (a listing and a 28.8 kB range request), for
/// its icon. A star with no such file gets an empty look, so it is not
/// asked for again; a network failure gets `None`.
fn fill_look((id, tic, sector): (uuid::Uuid, u64, u16)) -> Task<Message> {
    use naturae_client::mast;
    // The thread starts when the task is run, not when it is made.
    Task::perform(
        async move {
            runner::blocking(move || {
                let key = mast::find_light_curve(tic, sector).ok()?;
                let Some(key) = key else {
                    return Some(Look::default());
                };
                let bytes = mast::header_bytes(&key).ok()?;
                Some(look_of(&bytes))
            })
            .await
        },
        move |look| Message::LookFilled(id, look),
    )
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
                    look: Default::default(),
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

//! The iced program: the app's state, its messages, and what each one does.
//!
//! The app is an `iced::daemon` with one window for now (the menu-bar
//! panel and the tray come later). The work runs on its own thread
//! ([`crate::runner`]); its events arrive here as [`Message::Loop`] and
//! update the [`Model`], which the screens draw. The window has two groups
//! of screens, reading and computing ([`crate::wiki`]); what happens on the
//! Read screens arrives as [`Message::Read`] and never touches the model
//! of the work.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::window::{self, Screenshot};
use iced::{Size, Subscription, Task, keyboard, system, theme};
use naturae_client::events::Event;
use time::{OffsetDateTime, UtcOffset};
use transit_protocol::MeResponse;

use crate::brand::PRODUCT_NAME;
use crate::history::{self, History};
use crate::mark;
use crate::model::CapAction;
use crate::model::{Curves, FirstRun, LinkFailure, Model, Status};
use crate::preview::{self, SectorCurve, StarCurves};
use crate::runner::{self, Control, FromLink, FromLoop, LinkControl, MeFailure, Outside, Setup};
use crate::screens::computer::{self, Folder};
use crate::settings::{self, Appearance, Settings};
use crate::style::Mode;
use crate::text;
use crate::wiki::{self, Failure, Group, Place, Reading, opening_group};

/// Frames to wait before taking a screenshot, so fonts and layout settle.
const SCREENSHOT_AFTER_FRAMES: u32 = 8;
/// How often the search field's clock is looked at while a search waits
/// for the end of the typing.
const SEARCH_CLOCK: Duration = Duration::from_millis(50);
/// Longest wait for the loop when quitting (plan, "Pause, quit, sleep").
const QUIT_WAIT: Duration = Duration::from_secs(2);
/// How long quitting waits for a write to the app's folder.
const WRITE_WAIT: Duration = Duration::from_secs(2);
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
    },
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
    /// The browser and the clock of a link (tests hand in their own).
    pub outside: Outside,
    /// The name offered for this computer at the first run; `None` asks
    /// the system for the host name.
    pub computer_name: Option<String>,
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
    pub mark_clock: mark::Clock,
    pub mark_sheet: bool,
    pub caches: crate::chart::Caches,
    setup: Option<Setup>,
    token: Option<String>,
    control: Option<Control>,
    /// The cores of this computer (a picture says eight).
    pub cores: usize,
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
    Token(Result<Option<String>, String>),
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
    /// The person chose a sector of the star shown.
    ShowSector(u16),
    /// A click on a star of My stars: it is opened.
    OpenStar(uuid::Uuid),
    /// "All stars": back to the list.
    CloseStar,
    /// The person chose a sector of the star opened.
    ShowStarSector(u16),
    Tick,
    TogglePause,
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
    /// and the palette.
    SetAppearance(Appearance),
    /// "Disconnect this computer": asks first.
    Disconnect,
    DisconnectCancel,
    DisconnectConfirm,
    /// The site was told (or could not be).
    Disconnected(Result<(), String>),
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

fn now() -> OffsetDateTime {
    OffsetDateTime::now_utc()
}

impl App {
    pub fn boot(options: Options) -> (Self, Task<Message>) {
        let mut reading = Reading::default();
        // A screenshot shows the group its state belongs to.
        let mut group = Some(Group::Compute);
        let mut wiki_site = None;
        let mut screen = Screen::Now;
        let mut star_open = None;
        let mut history = History::memory();
        let mut tour = None;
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
            } => {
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
        let (settings, notes) = app_dir
            .as_deref()
            .map(settings::load_noted)
            .unwrap_or_default();
        for note in notes {
            eprintln!("{note}");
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
            // A picture needs no window on the screen: it is drawn all the
            // same, and saved.
            visible: screenshot.is_none() && tour.is_none(),
            ..window_settings()
        });
        let mut tasks = vec![open.map(Message::Opened)];
        if mode.is_none() && screenshot.is_none() {
            tasks.push(system::theme().map(Message::SystemMode));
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
            writes: runner::Writes::default(),
            explain,
            window_open: false,
            screen,
            history,
            star_open,
            star_sector: None,
            mark_clock,
            mark_sheet,
            caches: crate::chart::Caches::default(),
            setup,
            token: None,
            control: None,
            cores,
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

    /// The bytes downloaded today (local time), from the history.
    pub fn downloaded_today(&self) -> u64 {
        self.history
            .downloaded_on(self.model.today, self.model.offset)
    }

    /// Writes the settings, off the window's thread.
    fn save_settings(&self) -> Task<Message> {
        let Some(dir) = self.app_dir.clone() else {
            return Task::none();
        };
        let settings = self.settings.clone();
        Task::perform(
            self.writes
                .run(move || settings::save(&dir, &settings).map_err(|e| e.to_string())),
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
            Msg::Open(id) => self.read_page(id, None),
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
                let figures = self.reading.reader.arrived(&id, result, now);
                let mut tasks = Vec::new();
                if let Some(client) = &self.wiki {
                    for src in figures {
                        let (client, asked) = (Arc::clone(client), src.clone());
                        tasks.push(Task::perform(
                            runner::blocking(move || {
                                let bytes = client.figure(&asked).ok().flatten()?;
                                Some(iced::widget::svg::Handle::from_memory(bytes))
                            }),
                            move |figure| Message::Read(Msg::Figure(src.clone(), figure)),
                        ));
                    }
                }
                if *self.reading.history.current() == Place::Page(id) {
                    tasks.push(self.settle_page());
                }
                Task::batch(tasks)
            }
            Msg::Figure(src, figure) => {
                use wiki::page::Figure;
                self.reading
                    .reader
                    .figures
                    .insert(src, figure.map_or(Figure::Missing, Figure::Ready));
                Task::none()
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
        let Some(client) = self.wiki.clone() else {
            return Task::none();
        };
        let now = (self.outside.now)();
        let read = |msg: wiki::Msg| Message::Read(msg);
        let mut tasks = Vec::new();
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
                        runner::blocking(move || wiki::page::fetch(&client, &asked)),
                        move |result| read(wiki::Msg::Page(id.clone(), result)),
                    ));
                }
            }
            Place::Search | Place::Saved => {}
        }
        Task::batch(tasks)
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
        self.linking = None;
        if let Some(control) = &self.control
            && !control.quit(QUIT_WAIT)
        {
            eprintln!("quitting while an analysis runs; it is done again at the next start");
        }
        // What is being written to the app's folder is written before the
        // app is gone (a small file: well under the wait).
        if !self.writes.wait(WRITE_WAIT) {
            eprintln!("quitting before the app's settings were written");
        }
        iced::exit()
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
            Message::StartAtLogin(on) => self.model.set_start_at_login(on),
            Message::StartWorking => {
                // Only from "connected": the token saved by the link (or by
                // the command line) is read, and the work starts with it.
                let done = matches!(
                    self.model.connecting.as_ref().map(|c| &c.stage),
                    Some(FirstRun::Done { .. })
                );
                if done && self.control.is_none() {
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
                        let stopped = result.is_ok();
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
                    }
                }
            }
            Message::Me(Ok(me)) => self.model.me_arrived(me),
            Message::Me(Err(MeFailure::Offline)) => self.model.me_failed_offline(),
            Message::Me(Err(MeFailure::Refused)) => {}
            Message::Curves(id, curves) => {
                self.history.curves(id, &curves);
                self.model.curves_ready(id, curves);
            }
            Message::ShowSector(sector) => self.model.show_sector(sector),
            Message::OpenStar(id) => {
                if self.history.get(id).is_some() {
                    self.star_open = Some(id);
                    self.star_sector = None;
                }
            }
            Message::CloseStar => self.star_open = None,
            Message::ShowStarSector(sector) => self.star_sector = Some(sector),
            Message::Tick => {
                self.model.tick(now());
                // After midnight the daily limit starts again.
                let mut tasks = vec![self.load_explain(), self.check_cap()];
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
                    return self.start_loop();
                }
            }
            Message::Nav(screen) => {
                self.screen = screen;
                // The entry of the side bar is the list, not a star of it.
                self.star_open = None;
                let group = self.choose_group(Group::Compute);
                let measure = match screen {
                    Screen::Computer => self.measure(),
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
            Message::Disconnected(Ok(())) => {
                self.disconnect = None;
                self.token = None;
                self.me_asked = None;
                self.linking = None;
                self.screen = Screen::Now;
                self.model.not_connected();
                self.offer_name();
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
            Message::CloseRequested(_) | Message::Quit => {
                // Until the app keeps working in the menu bar, closing the
                // window quits.
                return self.quit();
            }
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

    pub fn theme(&self, _window: window::Id) -> iced::Theme {
        match self.mode {
            Mode::Night => iced::Theme::Dark,
            Mode::Day => iced::Theme::Light,
        }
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

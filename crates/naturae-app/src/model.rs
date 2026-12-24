//! What the window shows, as plain data: the work loop's events, the
//! account's counts from the site (`me`) and the clock go in; the screens
//! only read it. No iced, no threads, no network: tests feed it events.
//!
//! Every number here has one source (plan, "Honest content"): **task** and
//! **report** from the loop's events, **me** from the site, **local** from
//! what this app saw since it opened. Where a source is missing the model
//! says so ([`Count`]), and the screens put words there, never a number.

use std::sync::Arc;

use naturae_client::events::{Event, LoopError, WaitReason};
use naturae_client::work::Summary;
use time::{Date, Duration, OffsetDateTime, UtcOffset};
use transit_core::Report;
use transit_protocol::{CampaignProgress, MeResponse};
use uuid::Uuid;

use crate::preview::StarCurves;
use crate::report_view;
use crate::rules::PauseReason;

/// The shortest time a finished star stays on screen before a newer one
/// takes its place (D3): one star takes seconds, and a screen that changed
/// every few seconds could not be read.
pub const HOLD: Duration = Duration::seconds(20);

/// What the app is doing, in one word for the status pill and one
/// sentence under it.
#[derive(Debug, Clone, PartialEq)]
pub enum Status {
    /// The token is being read and the loop started; nothing heard yet.
    Starting,
    /// The loop runs: a star is in hand or the next one is being asked for.
    Working,
    /// Pause was asked for; the loop ends after the star in hand.
    Pausing,
    /// Paused by the person.
    Paused,
    /// Paused by the app: today's downloads reached the daily limit of
    /// "This computer" (`cap_mb` megabytes). The work goes on by itself
    /// after midnight, or when the limit is raised.
    DailyLimit { cap_mb: u64 },
    /// Paused by the app, by a rule of when to work (on battery, warm,
    /// in use, outside the hours). The work goes on by itself when the
    /// rule no longer holds, or at once with Resume.
    Rule(PauseReason),
    /// The site had no star to give; the loop asks again at `next`.
    WaitingForStar { next: OffsetDateTime },
    /// The site or the bucket cannot be reached; trying again at `next`.
    Offline { next: OffsetDateTime },
    /// The site asked this computer to slow down (429: it gives each
    /// computer only so many stars an hour); going on at `next`.
    SlowedDown { next: OffsetDateTime },
    /// Something else failed for a while (a server error, a star that
    /// could not be done); going on at `next`.
    Held { next: OffsetDateTime },
    /// Computing is switched off on the site; the loop waits for it.
    ComputeOff,
    /// The site needs a newer version (the command line's exit code 3).
    /// The text is the loop's, naming the versions.
    UpdateNeeded(String),
    /// The site no longer knows this computer's token (401).
    Disconnected,
    /// The account is not in the closed test.
    NotInTest,
    /// The account is blocked from volunteer computing.
    Blocked,
    /// The account has too many computers.
    TooManyDevices,
    /// Another program (the command line) works in the same state folder.
    Busy,
    /// No token on this computer.
    NotConnected,
    /// Anything else that ended the work; the loop's own text.
    Error(String),
}

impl Status {
    /// Whether the loop runs (or is starting) in this state.
    pub fn is_running(&self) -> bool {
        matches!(
            self,
            Status::Starting
                | Status::Working
                | Status::Pausing
                | Status::WaitingForStar { .. }
                | Status::Offline { .. }
                | Status::SlowedDown { .. }
                | Status::Held { .. }
                | Status::ComputeOff
        )
    }
}

/// What the daily download limit asks of the work (see
/// [`Model::cap_action`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CapAction {
    /// Nothing to change.
    None,
    /// Today's downloads reached the limit: no new star is to be claimed.
    Stop,
    /// The limit paused the work and no longer holds: the work goes on.
    Start,
}

/// What the rules of when to work ask of the work (see
/// [`Model::rule_action`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleAction {
    /// Nothing to change.
    None,
    /// A rule holds: the loop is to stop, as for a pause.
    Stop(PauseReason),
    /// The rule that paused the work no longer holds: the work goes on.
    Start,
    /// Still paused by a rule, but now by this one.
    Say(PauseReason),
}

/// Where the star in hand is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Step {
    /// Claimed or being downloaded.
    Download,
    /// Downloaded (or kept from an earlier run) and being searched.
    Search,
    /// Searched and checked by this program; the report is being sent.
    Send,
}

/// The light curves of a star, as far as the app has them.
#[derive(Debug, Clone, PartialEq)]
pub enum Curves {
    /// Downloaded; the app is reading the files (off the window's thread).
    Reading,
    /// Read: one curve (or the reason there is none) per file.
    Ready(Arc<StarCurves>),
    /// Picked up from the files an earlier run kept: the loop did not
    /// download it in this run, so its bytes never reached the app.
    Resumed,
}

/// A star this computer holds and has not finished.
#[derive(Debug, Clone, PartialEq)]
pub struct InHand {
    pub id: Uuid,
    pub tic: u64,
    /// From `Claimed` (the task) or `Downloading`; empty when the star was
    /// picked up from an earlier run straight at the search.
    pub sectors: Vec<u16>,
    pub campaign: Option<String>,
    pub step: Step,
    /// Picked up from the files an earlier run kept: no download, so no
    /// light curve reached the app for it.
    pub resumed: bool,
    /// `Downloaded`: the size of the files, and the sectors with none.
    pub bytes: Option<u64>,
    pub missing: Vec<u16>,
    /// The curves of the downloaded files.
    pub curves: Curves,
}

/// A star whose report is finished (`Analysed`).
#[derive(Debug, Clone, PartialEq)]
pub struct Finished {
    pub id: Uuid,
    pub tic: u64,
    /// When the report was finished.
    pub at: OffsetDateTime,
    pub wall_seconds: f64,
    /// Periodic signals plus single dips, as the loop counted them.
    pub signals: usize,
    pub experimental: bool,
    /// The report the loop sent, read for display. `None` if it could not
    /// be read (it was still sent as it was).
    pub report: Option<Report>,
    pub campaign: Option<String>,
    /// The site took it (`Sent`).
    pub sent: bool,
    /// Its light curves, for the chart (never a source of the report).
    pub curves: Curves,
    /// Picked up from the files of an earlier run.
    pub resumed: bool,
}

/// The finished star on screen, and since when.
#[derive(Debug, Clone, PartialEq)]
pub struct Shown {
    pub star: Finished,
    pub since: OffsetDateTime,
}

/// A number and where it comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// This computer, since the app opened.
    ThisComputer,
    /// The account, all its computers (`me`).
    Account,
}

/// One of the counts at the foot of the Now screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Count {
    Known {
        value: u64,
        source: Source,
    },
    /// No source has it.
    Unknown,
}

/// The connection to the site, for the account footer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    /// No answer yet.
    Unknown,
    Connected,
    Offline,
    NotConnected,
    Disconnected,
}

/// Why connecting this computer did not work. Each has its own words and
/// one action (`text::first_run`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LinkFailure {
    /// The owner refused the link on the site.
    Refused,
    /// The code's time is over.
    Expired,
    /// The site could not be reached, also after trying again.
    Offline,
    /// The account has as many computers as the site allows.
    TooManyDevices,
    /// The account is not in the closed test.
    NotInTest,
    /// The account is blocked from volunteer computing.
    Blocked,
    /// The site connected this computer, but what it sent could not be
    /// kept here (or was not what was asked for).
    NotSaved,
    /// Anything else, in the words of the error.
    Other(String),
}

/// The code on screen while the owner confirms it on the site.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CodeShown {
    pub user_code: String,
    /// The site's link page, where the code can be typed.
    pub page: String,
    /// The same page with the code filled in: the one the browser opens.
    pub page_with_code: String,
    /// When the code stops working.
    pub expires_at: OffsetDateTime,
    /// The browser could not be opened: the page's address is shown.
    pub browser_failed: bool,
}

/// Where the first run is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FirstRun {
    /// What the app does and uses, and the computer's name to choose.
    Welcome,
    /// The site is being asked for a code.
    Asking,
    /// The code is shown and the site is asked, now and then, whether the
    /// owner confirmed it.
    Code(CodeShown),
    /// Connected, under `label` on the account (`None` when the computer
    /// was connected already, by the command line). The work waits for
    /// "Start working".
    Done {
        label: Option<String>,
    },
    Failed(LinkFailure),
}

/// Connecting this computer to an account, in the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Connecting {
    pub stage: FirstRun,
    /// The computer's name on the account, as typed.
    pub name: String,
    /// "Start when I log in": off unless the person ticks it (D14). Kept
    /// here only; nothing reads it yet.
    pub start_at_login: bool,
}

/// Everything the window shows.
#[derive(Debug, Clone)]
pub struct Model {
    /// The local time zone, for times and "today".
    pub offset: UtcOffset,
    /// The demo build, against a test site on this computer.
    pub demo: bool,
    /// The clock, moved by events and ticks.
    pub now: OffsetDateTime,
    pub status: Status,
    /// Pause was asked for by the person (so the end of the loop is a pause).
    pub pause_asked: bool,
    /// The loop was asked to stop because today's downloads reached the
    /// daily limit, of this many megabytes.
    pub limit_asked: Option<u64>,
    /// The loop was asked to stop by a rule of when to work.
    pub rule_asked: Option<PauseReason>,
    pub in_hand: Vec<InHand>,
    pub shown: Option<Shown>,
    /// A newer finished star, waiting for [`HOLD`] to pass.
    pub next: Option<Finished>,
    pub me: Option<MeResponse>,
    /// The computers of the account, as the site last listed them.
    pub devices: Option<Vec<transit_protocol::AccountDevice>>,
    pub link: Link,
    /// Results sent by this computer on the local date `today`: those of
    /// the app's history as it opened (see [`Model::sent_before`]) and
    /// those sent since.
    pub sent_today: u64,
    pub today: Date,
    /// Stars analysed by this computer since the app opened.
    pub analysed_here: u64,
    /// Results sent by this computer since the site last gave the
    /// account's counts, which the site's count does not hold yet.
    pub sent_since_me: u64,
    /// The campaign of the last star claimed, as the site named it.
    pub last_campaign: Option<String>,
    /// The sector the person chose to see, for the star shown; `None`
    /// opens on [`report_view::first_sector`].
    pub sector: Option<u16>,
    /// The first run (or "Connect again"), while this computer has no
    /// token or has not started working with a new one.
    pub connecting: Option<Connecting>,
    /// The address of the account page, when the browser could not be
    /// opened on it from Now: it is said instead.
    pub account_page_unopened: Option<String>,
}

impl Model {
    pub fn new(now: OffsetDateTime, offset: UtcOffset, demo: bool) -> Self {
        Self {
            offset,
            demo,
            now,
            status: Status::Starting,
            pause_asked: false,
            limit_asked: None,
            rule_asked: None,
            in_hand: Vec::new(),
            shown: None,
            next: None,
            me: None,
            devices: None,
            link: Link::Unknown,
            sent_today: 0,
            today: now.to_offset(offset).date(),
            analysed_here: 0,
            sent_since_me: 0,
            last_campaign: None,
            sector: None,
            connecting: None,
            account_page_unopened: None,
        }
    }

    /// Moves the clock: a newer finished star replaces the one on screen
    /// once that one has been there for [`HOLD`], and "today" follows the
    /// local date.
    pub fn tick(&mut self, now: OffsetDateTime) {
        self.now = now;
        let date = now.to_offset(self.offset).date();
        if date != self.today {
            self.today = date;
            self.sent_today = 0;
        }
        let ready = self.shown.as_ref().is_none_or(|s| now - s.since >= HOLD);
        if ready && let Some(star) = self.next.take() {
            self.shown = Some(Shown { star, since: now });
            self.sector = None;
        }
    }

    /// A new run of the loop starts.
    pub fn started(&mut self, now: OffsetDateTime) {
        self.tick(now);
        self.status = Status::Starting;
        self.pause_asked = false;
        self.limit_asked = None;
        self.rule_asked = None;
        self.connecting = None;
        if self.link == Link::NotConnected {
            self.link = Link::Unknown;
        }
    }

    /// The person asked to pause.
    pub fn pause_asked(&mut self) {
        self.pause_asked = true;
        if self.status.is_running() {
            self.status = Status::Pausing;
        }
    }

    /// The results the app's history holds for the local date `today`,
    /// sent before this run of the app: "Today" counts on from them.
    pub fn sent_before(&mut self, sent: u64) {
        self.sent_today = sent;
    }

    /// What the daily download limit asks: `used` bytes were downloaded
    /// today, and `cap` is the limit in bytes (`None` for no limit).
    pub fn cap_action(&self, used: u64, cap: Option<u64>) -> CapAction {
        let over = cap.is_some_and(|cap| used >= cap);
        match &self.status {
            Status::DailyLimit { .. } if !over => CapAction::Start,
            // Pausing: the loop is ending already, whoever asked.
            Status::Pausing => CapAction::None,
            status if over && status.is_running() => CapAction::Stop,
            _ => CapAction::None,
        }
    }

    /// What the rules ask, `reason` being the one that holds now (none:
    /// `None`).
    pub fn rule_action(&self, reason: Option<PauseReason>) -> RuleAction {
        match (&self.status, reason) {
            (Status::Rule(_), None) => RuleAction::Start,
            (Status::Rule(old), Some(new)) if *old != new => RuleAction::Say(new),
            // Pausing: the loop is ending already, whoever asked.
            (Status::Pausing, _) => RuleAction::None,
            (status, Some(reason)) if status.is_running() => RuleAction::Stop(reason),
            _ => RuleAction::None,
        }
    }

    /// The loop was asked to stop by a rule: it ends after the star in
    /// hand.
    pub fn rule_asked(&mut self, reason: PauseReason) {
        self.rule_asked = Some(reason);
        if self.status.is_running() {
            self.status = Status::Pausing;
        }
    }

    /// A rule holds and no loop runs.
    pub fn rule_holds(&mut self, reason: PauseReason) {
        self.status = Status::Rule(reason);
        self.rule_asked = None;
        self.in_hand.clear();
    }

    /// The loop was asked to stop for the daily limit of `cap_mb`
    /// megabytes: it ends after the star in hand.
    pub fn limit_asked(&mut self, cap_mb: u64) {
        self.limit_asked = Some(cap_mb);
        if self.status.is_running() {
            self.status = Status::Pausing;
        }
    }

    /// The daily limit of `cap_mb` megabytes holds and no loop runs.
    pub fn limit_reached(&mut self, cap_mb: u64) {
        self.status = Status::DailyLimit { cap_mb };
        self.limit_asked = None;
        self.in_hand.clear();
    }

    /// No token on this computer: the first run opens at its welcome,
    /// with the name typed so far.
    pub fn not_connected(&mut self) {
        self.status = Status::NotConnected;
        self.link = Link::NotConnected;
        self.me = None;
        self.devices = None;
        self.in_hand.clear();
        match &mut self.connecting {
            Some(connecting) => connecting.stage = FirstRun::Welcome,
            None => {
                self.connecting = Some(Connecting {
                    stage: FirstRun::Welcome,
                    name: String::new(),
                    start_at_login: false,
                });
            }
        }
    }

    /// The computer's name, as the person types it; at most as long as
    /// the site keeps.
    pub fn set_name(&mut self, name: &str) {
        if let Some(connecting) = &mut self.connecting {
            connecting.name = name
                .chars()
                .filter(|c| !c.is_control())
                .take(transit_protocol::MAX_LABEL_CHARS)
                .collect();
        }
    }

    /// The name this computer is connected under: what was typed, as the
    /// site cleans it.
    pub fn name_to_send(&self) -> String {
        let typed = self.connecting.as_ref().map_or("", |c| c.name.as_str());
        transit_protocol::clean_label(typed)
    }

    pub fn set_start_at_login(&mut self, on: bool) {
        if let Some(connecting) = &mut self.connecting {
            connecting.start_at_login = on;
        }
    }

    fn stage(&mut self, stage: FirstRun) {
        if let Some(connecting) = &mut self.connecting {
            connecting.stage = stage;
        }
    }

    /// The site is being asked for a code.
    pub fn code_asked(&mut self) {
        self.stage(FirstRun::Asking);
    }

    /// The site gave a code that works for `expires_in` from `now`.
    pub fn code_arrived(
        &mut self,
        user_code: String,
        page: String,
        page_with_code: String,
        expires_in: std::time::Duration,
        now: OffsetDateTime,
    ) {
        self.now = now;
        let expires_at = now + Duration::try_from(expires_in).unwrap_or(Duration::ZERO);
        self.stage(FirstRun::Code(CodeShown {
            user_code,
            page,
            page_with_code,
            expires_at,
            browser_failed: false,
        }));
    }

    /// The browser could not be opened on the code's page.
    pub fn browser_failed(&mut self) {
        if let Some(Connecting {
            stage: FirstRun::Code(code),
            ..
        }) = &mut self.connecting
        {
            code.browser_failed = true;
        }
    }

    /// The token is saved (or was there already): connected. The work
    /// waits for the person.
    pub fn connected(&mut self, label: Option<String>) {
        self.stage(FirstRun::Done { label });
    }

    /// Connecting did not work. A site that needs a newer version is the
    /// "update needed" state of the whole app, not of this flow.
    pub fn link_failed(&mut self, failure: LinkFailure) {
        self.stage(FirstRun::Failed(failure));
    }

    /// The site answered the link with "update required".
    pub fn link_needs_update(&mut self, text: String) {
        self.connecting = None;
        self.status = Status::UpdateNeeded(text);
    }

    /// The person gave up the code on screen: back to the welcome.
    pub fn link_cancelled(&mut self) {
        self.stage(FirstRun::Welcome);
    }

    /// "Connect again", from the disconnected state: the flow opens
    /// straight at asking for a code, under the name the account had for
    /// this computer when the site last said it.
    pub fn connect_again(&mut self) {
        let name = self
            .me
            .as_ref()
            .map(|me| me.device.label.clone())
            .unwrap_or_default();
        self.not_connected();
        if let Some(connecting) = &mut self.connecting {
            if connecting.name.is_empty() {
                connecting.name = name;
            }
            connecting.stage = FirstRun::Asking;
        }
    }

    /// How long the code on screen still works; zero once its time is over.
    pub fn code_time_left(&self) -> Option<Duration> {
        match &self.connecting.as_ref()?.stage {
            FirstRun::Code(code) => Some((code.expires_at - self.now).max(Duration::ZERO)),
            _ => None,
        }
    }

    /// One event of the loop, seen at `now`.
    pub fn apply(&mut self, event: &Event, now: OffsetDateTime) {
        self.tick(now);
        // Pausing stays pausing until the loop ends.
        let pausing = self.status == Status::Pausing;
        let working = |model: &mut Self| {
            if !pausing {
                model.status = Status::Working;
            }
        };
        match event {
            Event::Recovered { .. } => working(self),
            Event::Claimed { id, tic, task } => {
                self.link = Link::Connected;
                self.last_campaign = Some(task.campaign.clone());
                let star = self.hold(*id, *tic);
                star.sectors = task.sectors.clone();
                star.campaign = Some(task.campaign.clone());
                star.step = Step::Download;
                working(self);
            }
            Event::Downloading { id, tic, sectors } => {
                let star = self.hold(*id, *tic);
                star.sectors = sectors.clone();
                star.step = Step::Download;
                working(self);
            }
            Event::Downloaded {
                id,
                tic,
                bytes,
                missing,
                ..
            } => {
                let star = self.hold(*id, *tic);
                star.bytes = Some(*bytes);
                star.missing = missing.clone();
                star.resumed = false;
                star.curves = Curves::Reading;
                star.step = Step::Search;
                working(self);
            }
            Event::Searching { id, tic, .. } => {
                let fresh = !self.in_hand.iter().any(|s| s.id == *id);
                let star = self.hold(*id, *tic);
                if fresh {
                    // No download this run: the files were kept from an
                    // earlier one, and the app never saw them.
                    star.resumed = true;
                    star.curves = Curves::Resumed;
                }
                star.step = Step::Search;
                working(self);
            }
            Event::Analysed {
                id,
                tic,
                wall_seconds,
                signals,
                report,
                experimental,
            } => {
                let held = self.star(*id);
                let campaign = held.and_then(|s| s.campaign.clone());
                let (curves, resumed) = held
                    .map(|s| (s.curves.clone(), s.resumed))
                    .unwrap_or((Curves::Resumed, true));
                if let Some(star) = self.in_hand.iter_mut().find(|s| s.id == *id) {
                    star.step = Step::Send;
                }
                self.analysed_here += 1;
                let finished = Finished {
                    id: *id,
                    tic: *tic,
                    at: now,
                    wall_seconds: *wall_seconds,
                    signals: *signals,
                    experimental: *experimental,
                    report: crate::searches::tess_report(report),
                    campaign,
                    sent: false,
                    curves,
                    resumed,
                };
                self.next = Some(finished);
                self.tick(now);
                working(self);
            }
            Event::Sent { id, .. } => {
                self.link = Link::Connected;
                self.sent_today += 1;
                self.sent_since_me += 1;
                self.in_hand.retain(|s| s.id != *id);
                for star in self
                    .shown
                    .iter_mut()
                    .map(|s| &mut s.star)
                    .chain(self.next.iter_mut())
                {
                    if star.id == *id {
                        star.sent = true;
                    }
                }
                working(self);
            }
            Event::GaveBack { id, .. } | Event::Dropped { id, .. } => {
                self.in_hand.retain(|s| s.id != *id);
            }
            Event::NoStar { retry_in, ending } => {
                self.link = Link::Connected;
                if !pausing && !ending {
                    let wait = Duration::try_from(*retry_in).unwrap_or(Duration::ZERO);
                    self.status = Status::WaitingForStar { next: now + wait };
                }
            }
            Event::Waiting { why, seconds } => {
                let next = now + Duration::seconds(i64::try_from(*seconds).unwrap_or(i64::MAX));
                if *why == WaitReason::Network {
                    self.link = Link::Offline;
                }
                if !pausing {
                    self.status = match why {
                        WaitReason::Network => Status::Offline { next },
                        WaitReason::RateLimited => Status::SlowedDown { next },
                        _ => Status::Held { next },
                    };
                }
            }
            Event::ComputeOff { .. } => {
                self.link = Link::Connected;
                if !pausing {
                    self.status = Status::ComputeOff;
                }
            }
            Event::ComputeBack => working(self),
            Event::Stopping { .. } => self.status = Status::Pausing,
            Event::Note(_) => {}
        }
    }

    /// The loop ended: a pause the person asked for, or a state that
    /// needs them.
    pub fn loop_ended(&mut self, result: &Result<Summary, std::sync::Arc<LoopError>>) {
        self.status = match result {
            // The person's pause is the one that stays; then a rule's;
            // then the daily limit's.
            Ok(_) => match (self.pause_asked, self.rule_asked, self.limit_asked) {
                (false, Some(reason), _) => Status::Rule(reason),
                (false, None, Some(cap_mb)) => Status::DailyLimit { cap_mb },
                _ => Status::Paused,
            },
            Err(error) => match &**error {
                LoopError::UpdateRequired(text) => Status::UpdateNeeded(text.clone()),
                LoopError::Disconnected => {
                    self.link = Link::Disconnected;
                    Status::Disconnected
                }
                LoopError::NotInTest => Status::NotInTest,
                LoopError::Blocked => Status::Blocked,
                LoopError::TooManyDevices(_) => Status::TooManyDevices,
                LoopError::Busy => Status::Busy,
                LoopError::Other(error) => Status::Error(format!("{error:#}")),
            },
        };
        // What was in hand stays in the state folder for the next start;
        // the strip shows only what is being worked on.
        self.in_hand.clear();
        self.pause_asked = false;
        self.limit_asked = None;
        self.rule_asked = None;
    }

    /// The account's counts arrived from the site.
    pub fn me_arrived(&mut self, me: MeResponse) {
        self.link = Link::Connected;
        self.me = Some(me);
        self.sent_since_me = 0;
    }

    /// The site could not be reached for the account's counts.
    pub fn me_failed_offline(&mut self) {
        if self.link != Link::Disconnected {
            self.link = Link::Offline;
        }
    }

    /// The curves of star `id` were read. They go wherever that star is:
    /// in hand, waiting for its turn, or on screen.
    pub fn curves_ready(&mut self, id: Uuid, curves: Arc<StarCurves>) {
        for star in self.in_hand.iter_mut().filter(|s| s.id == id) {
            star.curves = Curves::Ready(Arc::clone(&curves));
        }
        for star in self
            .shown
            .iter_mut()
            .map(|s| &mut s.star)
            .chain(self.next.iter_mut())
            .filter(|s| s.id == id)
        {
            star.curves = Curves::Ready(Arc::clone(&curves));
        }
    }

    /// The person chose a sector of the star shown.
    pub fn show_sector(&mut self, sector: u16) {
        self.sector = Some(sector);
    }

    fn star(&self, id: Uuid) -> Option<&InHand> {
        self.in_hand.iter().find(|s| s.id == id)
    }

    /// The star `id` in hand, added if it is new.
    fn hold(&mut self, id: Uuid, tic: u64) -> &mut InHand {
        if let Some(i) = self.in_hand.iter().position(|s| s.id == id) {
            return &mut self.in_hand[i];
        }
        self.in_hand.push(InHand {
            id,
            tic,
            sectors: Vec::new(),
            campaign: None,
            step: Step::Download,
            resumed: false,
            bytes: None,
            missing: Vec::new(),
            curves: Curves::Reading,
        });
        self.in_hand.last_mut().expect("just pushed")
    }

    // ------------------------------------------------------------ readings

    /// The star in hand the step strip shows: the newest one.
    pub fn strip(&self) -> Option<&InHand> {
        self.in_hand.last()
    }

    /// The finished star on screen.
    pub fn shown(&self) -> Option<&Finished> {
        self.shown.as_ref().map(|s| &s.star)
    }

    /// "Today": results this computer sent today (local time), from the
    /// app's history and this run.
    pub fn today(&self) -> Count {
        Count::Known {
            value: self.sent_today,
            source: Source::ThisComputer,
        }
    }

    /// The stars the account has searched, when the site said so: its
    /// answer plus what this computer sent after it.
    pub fn account_stars(&self) -> Option<u64> {
        match self.all_time() {
            Count::Known {
                value,
                source: Source::Account,
            } => Some(value),
            _ => None,
        }
    }

    /// "All time": stars the account analysed (`me`, plus what this
    /// computer sent after that answer), or, without an answer from the
    /// site, those this computer analysed since the app opened.
    pub fn all_time(&self) -> Count {
        match (&self.me, self.link) {
            (Some(me), Link::Connected) => Count::Known {
                value: me.stars_analysed + self.sent_since_me,
                source: Source::Account,
            },
            _ => Count::Known {
                value: self.analysed_here,
                source: Source::ThisComputer,
            },
        }
    }

    /// Agreement in percent: copies matching another computer among those
    /// compared, for the account. Unknown without `me` or before any copy
    /// was compared.
    pub fn agreement(&self) -> Count {
        let Some(me) = &self.me else {
            return Count::Unknown;
        };
        let compared = me.results_agreed + me.results_outvoted;
        if compared == 0 {
            return Count::Unknown;
        }
        Count::Known {
            value: (me.results_agreed * 100 + compared / 2) / compared,
            source: Source::Account,
        }
    }

    /// The account's results waiting for another copy (`me`).
    pub fn results_waiting(&self) -> Option<u64> {
        self.me.as_ref().map(|me| me.results_pending)
    }

    /// The campaign the screen is about: that of the star shown, else of
    /// the star in hand, else of the last claim. Its name as the site sent
    /// it, and its progress from `me` when the site listed it.
    pub fn campaign(&self) -> Option<(String, Option<&CampaignProgress>)> {
        let name = self
            .shown()
            .and_then(|s| s.campaign.clone())
            .or_else(|| self.strip().and_then(|s| s.campaign.clone()))
            .or_else(|| self.last_campaign.clone());
        match name {
            Some(name) => {
                let progress = self
                    .me
                    .as_ref()
                    .and_then(|me| me.campaigns.iter().find(|c| c.name == name));
                Some((name, progress))
            }
            // Before any task: the first campaign the site lists that
            // still has stars to confirm, else the last one listed.
            None => self
                .me
                .as_ref()
                .and_then(|me| {
                    me.campaigns
                        .iter()
                        .find(|c| c.done < c.tasks)
                        .or_else(|| me.campaigns.last())
                })
                .map(|c| (c.name.clone(), Some(c))),
        }
    }

    /// Whether the work in view is experimental: the star shown, else the
    /// account's campaigns. Every campaign is experimental until told
    /// otherwise.
    pub fn experimental(&self) -> Option<bool> {
        match (self.shown(), &self.me) {
            (Some(star), _) => Some(star.experimental),
            (None, Some(me)) => Some(me.experimental),
            (None, None) => None,
        }
    }
}

impl Model {
    /// The sector of the star shown whose curve is on screen: the one the
    /// person chose, else that of the strongest signal, else the first.
    pub fn sector_shown(&self) -> Option<u16> {
        let star = self.shown()?;
        let sectors: Vec<u16> = match &star.curves {
            Curves::Ready(c) => c.sector_list(),
            _ => star
                .report
                .as_ref()
                .map(|r| r.sectors.iter().map(|s| s.sector).collect())
                .unwrap_or_default(),
        };
        if let Some(chosen) = self.sector.filter(|s| sectors.contains(s)) {
            return Some(chosen);
        }
        match &star.curves {
            Curves::Ready(c) => report_view::first_sector(star.report.as_ref(), c),
            _ => sectors.first().copied(),
        }
    }
}

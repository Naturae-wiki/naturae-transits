//! Every sentence the person reads, in one place (D15), so a translation
//! can be added later. Words follow the plan's rules: *signal*, never
//! *planet found*; no score, no exclamation marks.

use time::{OffsetDateTime, UtcOffset};

use crate::brand::PRODUCT_NAME;
use transit_core::Flag;
use transit_protocol::{CampaignProgress, MeResponse};

use crate::model::{Count, Link, Model, Source, Status, Step};
use crate::rules::PauseReason;
use crate::wiki::Place;

/// The sentence that goes with every star and signal (plan, global
/// constraints).
pub fn not_a_planet(experimental: Option<bool>) -> &'static str {
    match experimental {
        Some(true) => "Experimental campaign. A signal is not a planet.",
        Some(false) => "A signal is not a planet until people have checked it.",
        None => "A signal is not a planet.",
    }
}

/// "14:32", local time.
pub fn clock(at: OffsetDateTime, offset: UtcOffset) -> String {
    let at = at.to_offset(offset);
    format!("{:02}:{:02}", at.hour(), at.minute())
}

/// "18259" -> "18,259".
pub fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A size in round words: "0 MB", "38 MB", "500 MB", "1.2 GB".
pub fn megabytes(bytes: u64) -> String {
    let mb = bytes as f64 / 1e6;
    if mb >= 1000.0 {
        let gb = (mb / 100.0).round() / 10.0;
        if gb.fract() == 0.0 {
            format!("{gb:.0} GB")
        } else {
            format!("{gb:.1} GB")
        }
    } else if mb > 0.0 && mb < 1.0 {
        "less than 1 MB".into()
    } else {
        format!("{mb:.0} MB")
    }
}

/// `1 star`, `2 stars`.
pub fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// The site the app works with: naturae.wiki, or, in the demo build,
/// the test site on this computer.
pub fn site(demo: bool) -> &'static str {
    if demo {
        "the test site"
    } else {
        "naturae.wiki"
    }
}

/// [`site`] at the start of a sentence.
pub fn site_first(demo: bool) -> &'static str {
    if demo {
        "The test site"
    } else {
        "naturae.wiki"
    }
}

/// The status pill's word.
pub fn pill(status: &Status) -> &'static str {
    match status {
        Status::Starting => "Starting",
        Status::Working => "Working",
        Status::Pausing => "Pausing",
        Status::Paused | Status::DailyLimit { .. } => "Paused",
        Status::Rule(PauseReason::OnBattery) => "Paused: on battery",
        Status::Rule(PauseReason::TooWarm) => "Paused: too warm",
        Status::Rule(PauseReason::NotIdle) => "Paused: not idle",
        Status::Rule(PauseReason::OutsideHours) => "Paused: outside hours",
        Status::WaitingForStar { .. } => "Waiting for a star",
        Status::Offline { .. } => "Offline",
        Status::SlowedDown { .. } | Status::Held { .. } => "Waiting",
        Status::ComputeOff => "Paused by the site",
        Status::UpdateNeeded(_) => "Update needed",
        Status::Disconnected => "Disconnected",
        Status::NotInTest | Status::Blocked | Status::TooManyDevices => "Stopped",
        Status::Busy => "Busy",
        Status::NotConnected => "Not connected",
        Status::Error(_) => "Stopped",
    }
}

/// One word beside "Now" in the side bar, so the state is seen from
/// every screen; `None` when there is nothing to say there.
pub fn side_status(status: &Status) -> Option<&'static str> {
    Some(match status {
        Status::Starting => "starting",
        Status::Working => "working",
        Status::Pausing => "pausing",
        Status::Paused | Status::DailyLimit { .. } | Status::Rule(_) | Status::ComputeOff => {
            "paused"
        }
        Status::WaitingForStar { .. } | Status::SlowedDown { .. } | Status::Held { .. } => {
            "waiting"
        }
        Status::Offline { .. } => "offline",
        Status::Busy => "busy",
        Status::UpdateNeeded(_) => "update",
        Status::NotInTest | Status::Blocked | Status::TooManyDevices | Status::Error(_) => {
            "stopped"
        }
        Status::Disconnected | Status::NotConnected => return None,
    })
}

/// The sentence under the pill, when nothing is in hand (or always, for
/// the states that need the person).
pub fn status_line(model: &Model) -> String {
    let at = |t: OffsetDateTime| clock(t, model.offset);
    let (site, first) = (site(model.demo), site_first(model.demo));
    match &model.status {
        Status::Starting => "Starting the work.".into(),
        Status::Working => format!("Asking {site} for the next star."),
        Status::Pausing => "Pausing after this star.".into(),
        Status::Paused => "Paused. Your computer is free.".into(),
        Status::Rule(PauseReason::OnBattery) => {
            "This computer is on battery. The work goes on when it is plugged in.".into()
        }
        Status::Rule(PauseReason::TooWarm) => {
            "This computer is warm. The work goes on when it has cooled.".into()
        }
        Status::Rule(PauseReason::NotIdle) => {
            "This computer is in use. The work goes on when it has been left alone.".into()
        }
        Status::Rule(PauseReason::OutsideHours) => {
            "Outside the hours you chose. The work goes on when they begin.".into()
        }
        Status::DailyLimit { cap_mb } => format!(
            "Today's download limit is reached ({}). The work goes on after midnight.",
            megabytes(cap_mb.saturating_mul(1_000_000))
        ),
        Status::WaitingForStar { next } => format!(
            "No star for this computer right now. Asking again at {}.",
            at(*next)
        ),
        Status::Offline { next } => format!(
            "{first} cannot be reached. Trying again at {}. Finished work is kept.",
            at(*next)
        ),
        Status::SlowedDown { next } => format!(
            "{first} asked this computer to slow down. The work goes on at {}. Finished work \
             is kept.",
            at(*next)
        ),
        Status::Held { next } => format!(
            "Could not go on just now. Trying again at {}. Finished work is kept.",
            at(*next)
        ),
        Status::ComputeOff => format!(
            "Computing is paused on {site}. Your finished work is kept and sent when it is back."
        ),
        Status::UpdateNeeded(_) => format!(
            "{first} needs a newer version of {PRODUCT_NAME}. Nothing is lost: finished \
             results were sent first."
        ),
        Status::Disconnected => "This computer is no longer connected to your account.".into(),
        Status::NotInTest => {
            "This account is not in the closed test of volunteer computing.".into()
        }
        Status::Blocked => "This account is blocked from volunteer computing.".into(),
        Status::TooManyDevices => {
            "Your account has too many computers. Remove one on your account page.".into()
        }
        Status::Busy => "The command-line program is working in this folder. Stop it to work \
                         from here."
            .into(),
        Status::NotConnected => format!("This computer is not connected to a {site} account."),
        Status::Error(_) => "Something stopped the work. Nothing finished is lost.".into(),
    }
}

/// A second line under the status: the loop's own words for the states
/// that have them, and what the account's counts say while no star comes.
pub fn status_detail(model: &Model) -> Option<String> {
    match &model.status {
        Status::WaitingForStar { .. } => waiting_detail(model.me.as_ref(), model.demo),
        // The loop's text speaks of the command line; the app's own words.
        Status::UpdateNeeded(_) => Some(format!(
            "This version of {PRODUCT_NAME} searches with {}.",
            naturae_client::searches::engines()
        )),
        Status::Error(text) => Some(text.clone()),
        Status::SlowedDown { .. } => Some(format!(
            "{} gives each computer only so many stars an hour. This is normal after a busy \
             hour, and nothing is wrong.",
            site_first(model.demo)
        )),
        Status::DailyLimit { .. } => Some("The limit is yours to change, in This computer.".into()),
        Status::Rule(_) => Some(
            "Resume works now all the same. The rule is yours to change, in This computer.".into(),
        ),
        s if opens_account_page(s) => model
            .account_page_unopened
            .as_ref()
            .map(|page| format!("The browser could not be opened. Your account page is {page}")),
        _ => None,
    }
}

/// Why no star comes, from the site's last answer about the account
/// (`me`). It never says every star is finished unless every open campaign has
/// all its stars confirmed: no star for this computer may also mean the
/// stars left are held by other volunteers.
pub fn waiting_detail(me: Option<&MeResponse>, demo: bool) -> Option<String> {
    let me = me?;
    if me.campaigns.is_empty() {
        return Some(format!("No campaign is open on {}.", site(demo)));
    }
    if me
        .campaigns
        .iter()
        .all(|c| c.tasks > 0 && c.done >= c.tasks)
    {
        return Some(
            "Every star of the open campaigns is confirmed. Nothing is left to search.".into(),
        );
    }
    if me.stars_analysed == 0 {
        return Some("The stars still open may be with other volunteers for now.".into());
    }
    // What the account sent and what waits is on the Agreement card.
    Some(
        "Each star goes to an account only once, so the stars still open may be with other \
         volunteers."
            .into(),
    )
}

/// The campaign card's progress: "3 of 46 stars confirmed", and what that
/// counts (the site's `done`: stars whose copies from different volunteers
/// agreed, and were checked when they had a signal).
pub fn campaign_progress(c: &CampaignProgress) -> (String, &'static str) {
    (
        format!(
            "{} of {} confirmed",
            thousands(c.done),
            plural(c.tasks, "star", "stars")
        ),
        CONFIRMED_MEANS,
    )
}

/// What "confirmed" means, said once on the Now screen.
pub const CONFIRMED_MEANS: &str =
    "Confirmed: the copies of different volunteers matched. Counts everyone's work.";

/// The short line of the side bar's campaign card.
pub fn campaign_kind(experimental: Option<bool>) -> &'static str {
    match experimental {
        Some(true) => "Test campaign · a signal is not a planet",
        Some(false) => "A signal is not a planet until people check it",
        None => "A signal is not a planet",
    }
}

/// The button of the daily limit's pause: it goes to "This computer".
pub const OPEN_COMPUTER: &str = "Open This computer";

/// The button next to the pill, if any.
pub fn action(status: &Status) -> Option<&'static str> {
    match status {
        Status::Pausing | Status::NotConnected | Status::UpdateNeeded(_) => None,
        // The limit is changed in "This computer": the way there.
        Status::DailyLimit { .. } => Some(OPEN_COMPUTER),
        Status::Disconnected => Some("Connect again"),
        s if opens_account_page(s) => Some("Open account page"),
        Status::Paused | Status::Rule(_) => Some("Resume"),
        s if s.is_running() => Some("Pause"),
        _ => Some("Try again"),
    }
}

/// Whether what helps in this state is on the account page of the site:
/// the account may not compute, or has too many computers.
pub fn opens_account_page(status: &Status) -> bool {
    matches!(
        status,
        Status::NotInTest | Status::Blocked | Status::TooManyDevices
    )
}

/// The step strip's words: each step's name, done or under way.
pub fn step_name(step: Step, now: Step) -> &'static str {
    match (step, step.cmp(&now)) {
        (Step::Download, std::cmp::Ordering::Equal) => "Downloading",
        (Step::Download, _) => "Downloaded",
        (Step::Search, std::cmp::Ordering::Equal) => "Searching",
        (Step::Search, _) => "Searched and checked",
        (Step::Send, std::cmp::Ordering::Equal) => "Sending",
        (Step::Send, _) => "Sent",
    }
}

/// "sector 12", "sectors 3, 4".
pub fn sectors(list: &[u16]) -> Option<String> {
    let names: Vec<String> = list.iter().map(u16::to_string).collect();
    match names.len() {
        0 => None,
        1 => Some(format!("sector {}", names[0])),
        _ => Some(format!("sectors {}", names.join(", "))),
    }
}

/// The label over the heading: how long ago the star shown was searched.
/// The eyebrow over a star of the history, shown while none is finished in
/// this run.
pub const LAST_SEARCHED_HERE: &str = "Last star searched here";

pub fn searched_ago(model: &Model) -> String {
    let Some(star) = model.shown() else {
        return "Now".into();
    };
    let minutes = (model.now - star.at).whole_minutes();
    match minutes {
        m if m < 1 => "Last searched".into(),
        m if m < 60 => format!("Searched {m} min ago"),
        m if m < 24 * 60 => format!("Searched at {}", clock(star.at, model.offset)),
        _ => "Last searched".into(),
    }
}

/// The caption of a count card.
pub fn count_caption(count: Count, account: &str, here: &str) -> String {
    match count {
        Count::Known {
            source: Source::Account,
            ..
        } => account.into(),
        Count::Known {
            source: Source::ThisComputer,
            ..
        } => here.into(),
        Count::Unknown => String::new(),
    }
}

/// The account footer's second line.
pub fn link_line(model: &Model) -> String {
    let device = model
        .me
        .as_ref()
        .map(|me| me.device.label.clone())
        .unwrap_or_else(|| "This computer".into());
    let state = match model.link {
        Link::Unknown => "connecting",
        Link::Connected => "connected",
        Link::Offline => "offline",
        Link::NotConnected => return "Not connected".into(),
        Link::Disconnected => "disconnected",
    };
    format!("{device} · {state}")
}

/// A flag of a periodic signal in words: what the engine saw, and what it
/// often means. Never a verdict.
pub fn flag(f: Flag) -> &'static str {
    match f {
        Flag::OddEvenMismatch => {
            "Odd and even dips differ in depth: often two stars eclipsing each other."
        }
        Flag::SecondaryEclipse => {
            "A second, shallower dip halfway between: often two stars eclipsing each other."
        }
        Flag::VShaped => "The dips are V-shaped, not flat: often a grazing eclipse of two stars.",
        Flag::TooDeep => "The dips are very deep: more often a star than anything smaller.",
        Flag::NearGaps => "The dips fall near gaps in the measurements.",
        Flag::FewTransits => "Only a few dips were seen.",
        Flag::PhaseLocked => {
            "The brightness also changes in step with the period: often two stars close together."
        }
    }
}

/// A flag in a few words, for a place too small for [`flag`]'s sentence.
pub fn flag_short(f: Flag) -> &'static str {
    match f {
        Flag::OddEvenMismatch => "odd and even dips differ",
        Flag::SecondaryEclipse => "a second dip in between",
        Flag::VShaped => "V-shaped dips",
        Flag::TooDeep => "very deep dips",
        Flag::NearGaps => "dips near gaps",
        Flag::FewTransits => "only a few dips",
        Flag::PhaseLocked => "brightness follows the period",
    }
}

/// The flags of a signal on one short line, for the "Strongest signal"
/// card: the first in a few words and how many more there are. Every flag
/// is said in full where the star is opened (My stars) and on Signals.
/// `None` without flags.
pub fn flags_line(flags: &[Flag]) -> Option<String> {
    let first = flag_short(*flags.first()?);
    Some(match flags.len() - 1 {
        0 => format!("Flag: {first}."),
        more => format!("Flags: {first}, and {more} more."),
    })
}

/// A relative depth as a percentage with three significant digits:
/// 0.000248 -> "0.0248 %".
pub fn percent(depth: f64) -> String {
    let p = depth * 100.0;
    let decimals = if p >= 1.0 {
        2
    } else if p >= 0.1 {
        3
    } else {
        4
    };
    format!("{p:.decimals$} %")
}

/// The period range the search tries, while it runs (plan, D2): a range,
/// never a count of trials.
pub fn trying_periods(lo: f64, hi: f64) -> String {
    format!("trying periods from {lo:.1} to {hi:.1} days")
}

/// Under "No repeating dip in this star.": the single dips and the
/// star's own variation, from the report, when it has them.
pub fn no_signal_detail(single_dips: usize, varies_every: Option<f64>) -> Option<String> {
    let mut parts = Vec::new();
    if single_dips > 0 {
        parts.push(plural(single_dips as u64, "single dip", "single dips"));
    }
    if let Some(days) = varies_every {
        parts.push(format!(
            "its brightness varies by itself (every {days:.1} days)"
        ));
    }
    (!parts.is_empty()).then(|| parts.join("; "))
}

/// Under the marks of a periodic signal.
pub fn pattern_legend(period_days: f64) -> String {
    format!("where a {period_days:.2}-day pattern would dip")
}

/// Under the mark of a single dip.
pub const SINGLE_DIP_LEGEND: &str = "a single dip";

/// The dotted line at the depth of the pattern.
pub fn depth_legend(depth: f64) -> String {
    format!("its depth, {}", percent(depth))
}

/// Where the chart would be, when there is no curve to draw.
pub mod chart {
    pub const NOTHING_YET: &str = "Nothing to draw yet.";
    pub const READING: &str = "Reading the light curve.";
    pub const RESUMED: &str = "This star was picked up from the files an earlier run kept, \
                               so its light curve never reached the app and cannot be drawn. \
                               The numbers below come from its report.";
    pub const NO_SIGNAL: &str = "No repeating dip found in this sector.";
    pub const NO_REPORT: &str = "The report could not be read here, so nothing is marked.";

    pub fn too_few(sector: u16) -> String {
        format!("Sector {sector} has too few good measurements to draw or to search.")
    }

    pub fn unreadable(sector: u16, why: &str) -> String {
        format!("The file of sector {sector} could not be read: {why}.")
    }

    pub fn not_downloaded(sector: u16) -> String {
        format!("No file of sector {sector} reached the app.")
    }

    /// Under the folded curve.
    /// The sector is named when the star has several.
    pub fn folded(dips: u32, period_days: f64, sector: Option<u16>) -> String {
        let mut line = format!(
            "{} folded on {period_days:.2} days",
            super::plural(u64::from(dips), "dip", "dips")
        );
        if let Some(sector) = sector {
            line.push_str(&format!(", sector {sector}"));
        }
        line
    }
}

/// The first run: connecting this computer with a short code.
pub mod first_run {
    use time::Duration;

    use super::{site, site_first};
    use crate::brand::PRODUCT_NAME;
    use crate::model::LinkFailure;

    pub const WELCOME: &str = "Connect this computer";
    pub const CONFIRM: &str = "Confirm this code";
    pub const NAME_LABEL: &str = "This computer's name on your account";
    pub const NAME_HINT: &str = "For example: Kitchen computer";
    pub const CONNECT: &str = "Connect this computer";
    pub const CODE_LABEL: &str = "Your code";
    pub const OPEN_AGAIN: &str = "Open the page again";
    pub const CANCEL: &str = "Cancel";
    pub const START: &str = "Start working";
    pub const TRY_AGAIN: &str = "Try again";
    pub const OTHER: &str = "Connecting did not work.";
    /// What every signal comes with, also before the first star.
    pub const NOT_A_PLANET: &str = "A signal is not a planet: most are stars eclipsing each \
                                    other, spots, or noise of the telescope.";

    /// What the app does, in three sentences.
    pub fn what_it_does(demo: bool) -> [String; 3] {
        let site = site(demo);
        [
            format!(
                "{PRODUCT_NAME} takes stars from {site}, one at a time, and downloads how \
                 bright the TESS telescope saw each one."
            ),
            "It searches each star for small dips in brightness that repeat.".into(),
            format!(
                "It sends a report of what it found back to {site}, where it is compared \
                 with the report of another volunteer."
            ),
        ]
    }

    /// What the app uses of the computer: only what this version does.
    pub const WHAT_IT_USES: [&str; 4] = [
        "One star at a time, unless you choose more.",
        "The search runs at the lowest priority, behind everything else you do.",
        "About 2 MB downloaded for each star and sector, up to 500 MB a day.",
        "It pauses while this computer is on battery, and whenever you want.",
    ];

    /// Under the button of the welcome.
    pub fn connect_note(demo: bool) -> String {
        format!(
            "You confirm it in your browser, signed in to your {} account.",
            site(demo)
        )
    }

    pub fn asking(demo: bool) -> String {
        format!("Asking {} for a code.", site(demo))
    }

    /// Under the heading of the code.
    pub fn confirm(demo: bool) -> String {
        format!("Sign in on {} and confirm.", site(demo))
    }

    /// "9:42", from the time the code still works.
    pub fn countdown(left: Duration) -> String {
        let seconds = left.whole_seconds().max(0);
        format!("{}:{:02}", seconds / 60, seconds % 60)
    }

    /// "The code works for 9:42 more."
    pub fn code_works_for(left: Duration) -> String {
        if left <= Duration::ZERO {
            "The code's time is over.".into()
        } else {
            format!("The code works for {} more.", countdown(left))
        }
    }

    /// Whether the browser opened, and where to go if it did not.
    pub fn browser(failed: bool, page: &str) -> String {
        if failed {
            format!("The browser could not be opened. Open {page} yourself and enter the code.")
        } else {
            format!("The page was opened in your browser. If it was not: {page}")
        }
    }

    pub fn listed_as(name: &str) -> String {
        format!("This computer will be listed on your account as “{name}”.")
    }

    /// The heading once connected; without a name when the computer was
    /// connected before (by the command line).
    pub fn connected(label: Option<&str>) -> String {
        match label {
            Some(label) => format!("Connected as {label}."),
            None => "This computer is already connected.".into(),
        }
    }

    pub const NOTHING_YET: &str = "Nothing has started yet. The work begins when you say so.";

    pub fn start_at_login() -> String {
        format!("Start {PRODUCT_NAME} when I log in")
    }

    /// Why connecting did not work, in one short sentence.
    pub fn failure(failure: &LinkFailure, demo: bool) -> String {
        let (site, first) = (site(demo), site_first(demo));
        match failure {
            LinkFailure::Refused => format!("The link was refused on {site}."),
            LinkFailure::Expired => "The code expired.".into(),
            LinkFailure::Offline => format!("{first} cannot be reached."),
            LinkFailure::TooManyDevices => {
                "Your account has as many computers as it can have.".into()
            }
            LinkFailure::NotInTest => "This account is not in the closed test.".into(),
            LinkFailure::Blocked => "This account is blocked from volunteer computing.".into(),
            LinkFailure::NotSaved => "The connection could not be kept on this computer.".into(),
            LinkFailure::Other(_) => OTHER.into(),
        }
    }

    /// A second, smaller line for some failures: what it means, or what
    /// to do.
    pub fn failure_detail(failure: &LinkFailure, demo: bool) -> Option<String> {
        match failure {
            LinkFailure::Expired => Some("Nothing was connected.".into()),
            LinkFailure::Refused => Some("Nothing was connected.".into()),
            LinkFailure::Offline => {
                Some("It was asked several times. Check the connection of this computer.".into())
            }
            LinkFailure::TooManyDevices => Some("Remove one on your account page.".into()),
            LinkFailure::NotSaved => Some(format!(
                "{} accepted the link, but what it sent could not be kept here. The computer \
                 may now appear on your account page: remove it there, then connect again.",
                site_first(demo)
            )),
            LinkFailure::Other(text) if !text.is_empty() => Some(text.clone()),
            _ => None,
        }
    }

    /// The one action of a failure.
    pub fn failure_action(failure: &LinkFailure) -> &'static str {
        match failure {
            LinkFailure::Expired => "Get a new code",
            LinkFailure::TooManyDevices | LinkFailure::NotSaved => "Open account page",
            _ => TRY_AGAIN,
        }
    }

    /// Whether the action opens the account page (then "Try again" is
    /// offered beside it, to come back from the browser).
    pub fn opens_account_page(failure: &LinkFailure) -> bool {
        matches!(failure, LinkFailure::TooManyDevices | LinkFailure::NotSaved)
    }
}

// --------------------------------------------------- my stars and signals

/// The months, short.
const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// "10 Dec 2026, 10:49", local time.
pub fn day_time(at: OffsetDateTime, offset: UtcOffset) -> String {
    let local = at.to_offset(offset);
    format!(
        "{} {} {}, {}",
        local.day(),
        MONTHS[usize::from(u8::from(local.month())) - 1],
        local.year(),
        clock(at, offset)
    )
}

/// The words for each search of `crate::searches`.
pub mod searches {
    pub const TESS_NAME: &str = "Dips in starlight, from TESS";
    pub const TESS_WHAT: &str = "Looks for small dips that repeat in the brightness of stars, \
                                 as measured by the TESS space telescope.";
}

/// Under a long list: the button for the rows after those shown.
pub fn show_more(left: usize) -> String {
    format!("Show more ({} left)", thousands(left as u64))
}

/// The simple view of the Now screen.
pub mod simple {
    use crate::model::Status;

    /// Followed by the star in hand.
    pub const LOOKING_AT: &str = "Now this computer is looking at ";

    /// The heading when no star is in hand. The sentence under it says why.
    pub fn heading(status: &Status) -> &'static str {
        match status {
            Status::Starting | Status::Working => "This computer is about to look at a star.",
            Status::Pausing
            | Status::Paused
            | Status::Rule(_)
            | Status::DailyLimit { .. }
            | Status::ComputeOff => "This computer is resting.",
            Status::WaitingForStar { .. }
            | Status::Offline { .. }
            | Status::SlowedDown { .. }
            | Status::Held { .. } => "This computer is waiting for a star.",
            _ => "This computer is not looking at stars.",
        }
    }

    /// What the search does, with the days of the star in hand once its
    /// measurements are here.
    pub fn reads(days: Option<f64>) -> String {
        let what = match days {
            Some(days) => format!("{days:.1} days of brightness"),
            None => "the brightness".into(),
        };
        format!(
            "It reads {what} measured by the TESS telescope, and looks for small dips that \
             come back at a steady pace."
        )
    }

    /// "Brightness of TIC 261136679 in sector 1. The marks show where a
    /// 6.27-day pattern would dip."
    pub fn caption(tic: u64, sector: Option<u16>, period_days: Option<f64>) -> String {
        let mut line = format!("Last searched: the brightness of TIC {tic}");
        if let Some(sector) = sector {
            line.push_str(&format!(" in sector {sector}"));
        }
        line.push('.');
        if let Some(days) = period_days {
            line.push_str(&format!(
                " The marks show where a {days:.2}-day pattern would dip."
            ));
        }
        line
    }

    pub const CONTRIBUTION: &str = "Your contribution";
    pub const TODAY: &str = "sent by this computer today";
    pub const ALL_ACCOUNT: &str = "stars searched by your account";
    pub const ALL_HERE: &str = "stars searched here since the app opened";
    pub const EARLIER: &str = "Earlier today";
    pub const EARLIER_NONE: &str = "No star finished today yet.";

    /// The button to the account's page.
    pub fn open_on(demo: bool) -> String {
        format!("Open on {}", super::site(demo))
    }
}

/// "This computer".
pub mod computer {
    use time::{Duration, OffsetDateTime, UtcOffset};
    use transit_protocol::AccountDevice;

    use super::{MONTHS, megabytes, plural};
    use crate::rules::Thermal;
    use crate::settings::{Appearance, Layout};

    pub const ABOUT: &str = "How much of this computer the work may use. Every choice here \
                             is kept on this computer only.";

    pub const WORK: &str = "Work";
    pub const LOGIN: &str = "Start at login";
    pub const LOGIN_ABOUT: &str = "Started at login, it opens no window: only its icon. \
                                   Off unless you turn it on.";
    /// A test build never installs itself.
    pub const LOGIN_DEMO: &str = "The demo build never starts at login.";
    pub const LOGIN_NO_WAY: &str = "This computer gives no way to start it at login.";
    pub const LOGIN_ODD_PATH: &str = "The place this app is in has a name that cannot be \
                                      written into a start at login. Move the app first.";
    pub const LOGIN_UNREADABLE: &str = "something that could not be read";

    /// The entry on this computer starts something else: said, never
    /// changed unasked.
    pub fn login_names_other(named: &str) -> String {
        format!(
            "The start at login on this computer names another place: {named}. Nothing was \
             changed. Turn it on again to start this copy, or off to remove it."
        )
    }

    /// macOS runs a downloaded app from a copy of its own until it is moved.
    pub fn login_moved() -> String {
        format!(
            "Move {} to the Applications folder and open it from there first.",
            crate::brand::PRODUCT_NAME
        )
    }

    pub fn login_failed(why: &str) -> String {
        format!("The start at login could not be changed: {why}")
    }

    pub const NETWORK: &str = "Network";
    pub const WHEN: &str = "When to work";

    pub const ON: &str = "On";
    pub const OFF: &str = "Off";
    pub const BATTERY: &str = "Pause on battery";
    pub const WARM: &str = "Pause when warm";
    pub const IDLE: &str = "Only when not in use";
    pub const HOURS: &str = "Only between";
    pub const HOURS_FROM: &str = "from";
    pub const HOURS_TO: &str = "to";
    pub const HOURS_NOTE: &str = "The hours of this computer's clock. Any hour when off.";
    pub const WHEN_NOTE: &str = "A rule pauses after the star in hand, and the work goes on \
                                 by itself. Checked every half minute.";

    /// Under "Pause on battery": what the system says now.
    pub fn battery_now(on_battery: Option<bool>) -> &'static str {
        match on_battery {
            Some(true) => "This computer is on battery now.",
            Some(false) => "This computer is plugged in now.",
            None => {
                "This system does not tell whether it is on battery: the rule does nothing here."
            }
        }
    }

    /// Under "Pause when warm".
    pub fn warm_now(thermal: Option<Thermal>) -> &'static str {
        match thermal {
            Some(Thermal::Nominal) => {
                "Pauses when the system says it is under serious heat. Now: normal."
            }
            Some(Thermal::Fair) => {
                "Pauses when the system says it is under serious heat. Now: a little warm."
            }
            Some(Thermal::Serious | Thermal::Critical) => {
                "Pauses when the system says it is under serious heat. Now: warm."
            }
            None => "This system does not tell how warm it is: the rule does nothing here.",
        }
    }

    /// "5 min": a choice of "Only when not in use".
    pub fn idle_choice(minutes: u32) -> String {
        format!("{minutes} min")
    }

    /// Under "Only when not in use".
    pub fn idle_now(idle_seconds: Option<u64>) -> &'static str {
        match idle_seconds {
            Some(_) => "Works only after this long without a key or the mouse.",
            None => "This system does not tell when it was last used: the rule cannot work here.",
        }
    }

    pub const APPEARANCE: &str = "Appearance";
    pub const COMPUTERS: &str = "Your devices";
    pub const THIS_ONE: &str = "this one";
    /// Under the list: removing one is done signed in, on the site.
    pub fn computers_remove(site: &str) -> String {
        format!("To rename or remove a device, open your account page on {site}.")
    }

    /// "Mac", "Linux", "Windows", from `macos-aarch64` and the like.
    pub fn platform(platform: &str) -> String {
        let os = platform.split('-').next().unwrap_or(platform);
        match os {
            "macos" => "Mac".into(),
            "linux" => "Linux".into(),
            "windows" => "Windows".into(),
            "android" => "Android".into(),
            "ios" => "iPhone or iPad".into(),
            _ => platform.to_string(),
        }
    }

    /// "Naturae app 0.1.0", "command line 0.1.0", from the client string.
    pub fn program(client: &str) -> String {
        let (name, version) = client.split_once(' ').unwrap_or((client, ""));
        let name = match name {
            "naturae-desktop" => "Naturae app",
            "naturae-transits" => "command line",
            "naturae-mobile" => "phone app",
            other => other,
        };
        format!("{name} {version}").trim_end().to_string()
    }

    /// "Mac · Naturae app 0.1.0 · linked 10 Dec 2026".
    pub fn computer_about(d: &AccountDevice, offset: UtcOffset) -> String {
        let linked = d.linked_at.to_offset(offset).date();
        format!(
            "{} · {} · linked {} {} {}",
            platform(&d.platform),
            program(&d.client),
            linked.day(),
            MONTHS[usize::from(u8::from(linked.month())) - 1],
            linked.year()
        )
    }

    /// "200 stars sent".
    pub fn computer_sent(d: &AccountDevice) -> String {
        format!("{} sent", plural(d.stars_sent, "star", "stars"))
    }

    /// What a device is doing, by the site's rule: heard of in the last 30
    /// minutes and holding a star, working; heard of, holding none, idle;
    /// not heard of for longer, offline.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub enum State {
        Working,
        Idle,
        Offline,
    }

    pub fn state(d: &AccountDevice, now: OffsetDateTime) -> State {
        if now - d.last_used_at > Duration::minutes(30) {
            State::Offline
        } else if d.holding > 0 {
            State::Working
        } else {
            State::Idle
        }
    }

    /// "2 devices · 1 working now".
    pub fn summary(devices: &[AccountDevice], now: OffsetDateTime) -> String {
        let working = devices
            .iter()
            .filter(|d| state(d, now) == State::Working)
            .count() as u64;
        format!(
            "{} · {} working now",
            plural(devices.len() as u64, "device", "devices"),
            if working == 0 {
                "none".to_string()
            } else {
                working.to_string()
            }
        )
    }

    /// "Working on 2 stars"; or the state and when it was last heard of:
    /// "Idle · seen just now", "Offline · seen 2 days ago".
    pub fn computer_seen(d: &AccountDevice, now: OffsetDateTime) -> String {
        let word = match state(d, now) {
            State::Working => {
                return format!("Working on {}", plural(d.holding, "star", "stars"));
            }
            State::Idle => "Idle",
            State::Offline => "Offline",
        };
        format!("{word} · {}", seen_ago(now - d.last_used_at))
    }

    fn seen_ago(ago: Duration) -> String {
        if ago < Duration::minutes(5) {
            "seen just now".into()
        } else if ago < Duration::hours(1) {
            format!("seen {} min ago", ago.whole_minutes())
        } else if ago < Duration::days(1) {
            format!("seen {} h ago", ago.whole_hours())
        } else {
            format!(
                "seen {} ago",
                plural(ago.whole_days() as u64, "day", "days")
            )
        }
    }

    pub const ACCOUNT: &str = "Account";
    pub const DATA: &str = "Data";
    pub const ABOUT_APP: &str = "About";

    pub const JOBS: &str = "Stars at a time";

    /// Under "Stars at a time": the cores, and why the choice stops where
    /// it does.
    pub fn jobs_note(cores: usize, most: usize) -> String {
        let cores = plural(cores as u64, "core", "cores");
        let most = if most == 1 {
            "one star at a time".to_string()
        } else {
            format!("at most {most} stars at a time")
        };
        format!(
            "This computer has {cores}: {most}. Each star uses one core, at the lowest \
             priority, so what you do comes first."
        )
    }

    pub const JOBS_RESTART: &str = "A change takes effect after the star in hand.";

    pub const RATE: &str = "Download speed";
    pub const RATE_NOTE: &str = "The fastest the light curves are downloaded.";

    pub fn rate(mbps: f64) -> String {
        if mbps.fract() == 0.0 {
            format!("{mbps:.0} Mbit/s")
        } else {
            format!("{mbps:.1} Mbit/s")
        }
    }

    pub const NO_CAP: &str = "No limit";
    pub const DAILY: &str = "Daily download limit";

    /// "Downloaded today: 38 MB of 500 MB."
    pub fn downloaded_today(used: u64, cap: Option<u64>) -> String {
        match cap {
            Some(cap) => format!(
                "Downloaded today: {} of {}. At the limit, no new star is taken until \
                 midnight; the star in hand is finished.",
                megabytes(used),
                megabytes(cap)
            ),
            None => format!("Downloaded today: {}.", megabytes(used)),
        }
    }

    pub const PALETTE: &str = "Colours";
    pub const LARGER_TEXT: &str = "Larger text";
    pub const LARGER_TEXT_NOTE: &str =
        "Everything in the window a quarter larger. The window grows with it.";
    pub const REDUCE_MOTION: &str = "Reduce motion";

    /// What the mark does now, and why: `calm` is how it is drawn,
    /// `chosen` this switch.
    pub fn reduce_motion_note(calm: bool, chosen: bool) -> &'static str {
        match (calm, chosen) {
            (_, true) => "The mark does not move: it only grows dimmer and brighter, slowly.",
            (true, false) => {
                "The system asks for less motion, so the mark does not move. \
                 The system's setting is read when Naturae starts."
            }
            (false, false) => {
                "The mark moves as on the website. The system's own setting is followed too, \
                 read when Naturae starts."
            }
        }
    }

    pub const SEARCHES: &str = "Searches";
    /// Beside a search this computer takes part in.
    pub const SEARCH_ON: &str = "on";

    pub const LAYOUT: &str = "The Now screen";

    pub fn layout(l: Layout) -> &'static str {
        match l {
            Layout::Observatory => "Full",
            Layout::Simple => "Simple",
        }
    }

    pub fn layout_note(l: Layout) -> &'static str {
        match l {
            Layout::Observatory => "Every number of the last star, with its chart.",
            Layout::Simple => "What this computer is doing, in plain sentences.",
        }
    }

    pub fn appearance(a: Appearance) -> &'static str {
        match a {
            Appearance::System => "Follow the system",
            Appearance::Night => "Night",
            Appearance::Day => "Day",
        }
    }

    pub const ACCOUNT_NAME: &str = "Account";
    pub const COMPUTER_NAME: &str = "This computer's name";
    /// In place of a name the site has not told yet.
    pub const NOT_KNOWN: &str = "not known yet: the site has not answered";
    pub const DISCONNECT: &str = "Disconnect this computer";
    pub const DISCONNECT_YES: &str = "Disconnect";
    pub const DISCONNECT_NO: &str = "Keep it connected";

    /// What disconnecting does, with the results that would stay unsent.
    pub fn disconnect_ask(waiting: usize, site: &str) -> String {
        let lost = match waiting {
            0 => "No finished result is waiting to be sent.".to_string(),
            n => format!(
                "{} not sent yet: {} will not be sent after this.",
                plural(n as u64, "finished result is", "finished results are"),
                if n == 1 { "it" } else { "they" }
            ),
        };
        format!(
            "The work stops after the star in hand, and {site} forgets this computer. {lost} \
             What your account already sent stays."
        )
    }

    pub const DISCONNECT_STOPPING: &str = "Stopping the work, then disconnecting.";

    pub fn disconnect_failed(site: &str) -> String {
        format!(
            "{site} did not confirm, so this computer is still connected, and paused. Try \
             again when the site can be reached, or remove this computer on your account page. \
             \"{FORGET_HERE}\" deletes its token from this computer only: the site is not \
             told, and the computer stays listed on your account until you remove it there."
        )
    }

    pub const FORGET_HERE: &str = "Forget on this computer";
    pub const FORGETTING: &str = "Deleting the token from this computer.";

    pub const SHOW: &str = "Show";
    pub const FOLDER_MISSING: &str = "not made yet";
    pub const FOLDER_SIZING: &str = "measuring";
    pub const WORK_FOLDER: &str = "Work in hand";
    pub const CACHE_FOLDER: &str = "of which light curves being searched";
    pub const APP_FOLDER: &str = "Settings and history";
    pub const DATA_NOTE: &str = "Nothing leaves this computer except the reports, their file \
                                 digests, the program's version and the platform.";

    pub const VERSION: &str = "Version";
    pub const ENGINE: &str = "Search engine";
    pub const PROTOCOL: &str = "Protocol";
    pub const LICENCE: &str = "Licence";
    pub const FONTS: &str = "Fonts";
    pub const FONTS_VALUE: &str = "Newsreader, Hanken Grotesk and JetBrains Mono, each \
                                   under the SIL Open Font License 1.1";
}

/// The words of My stars and of Signals: what this computer's history
/// holds.
pub mod history {
    use naturae_client::events::{DropCause, GiveBackCause};

    use transit_protocol::{Standing, StandingState};

    use super::{plural, site, thousands};
    use crate::history::{Kind, Outcome, Record, Signal};

    /// Over the list of My stars. The account's count is the site's
    /// (`me`): every computer of the account.
    pub fn stars_header(account: Option<u64>, demo: bool) -> String {
        const HERE: &str = "Stars this app has searched on this computer.";
        match account {
            Some(n) => format!("{HERE} Your account has searched {} in all.", thousands(n)),
            None => format!(
                "{HERE} Your account's count is shown once {} answers.",
                site(demo)
            ),
        }
    }

    pub const STARS_EMPTY: &str =
        "No star yet. When this computer has searched one, it appears here.";

    pub const ALL_STARS: &str = "All stars";

    /// Where the curve of an opened star would be, when it was not kept.
    pub const NO_CURVE: &str = "The curve is not kept for this star. The numbers come from \
                                its report.";
    pub const NO_REPORT: &str = "No report of this star was finished on this computer.";
    pub const REPORT_UNREAD: &str = "The report was sent as it was, but could not be read here.";
    pub const NO_SIGNAL: &str = "No repeating dip in this star.";

    /// What a search found, in a few words.
    pub fn result(record: &Record) -> String {
        if record.analysed_at.is_none() {
            return "not searched here".into();
        }
        if record.signals.is_none() {
            return "report not readable here".into();
        }
        let repeating = record.periodic().count() as u64;
        let single = record.lone_dips().count() as u64;
        let mut parts = Vec::new();
        if repeating > 0 {
            parts.push(plural(repeating, "repeating signal", "repeating signals"));
        }
        if single > 0 {
            parts.push(plural(single, "single dip", "single dips"));
        }
        if parts.is_empty() {
            return "no repeating dip".into();
        }
        parts.join(", ")
    }

    /// What became of a sent report among the others' results, in a few
    /// words: "confirmed by 1 other volunteer".
    pub fn standing(s: &Standing) -> String {
        match s.state {
            StandingState::Pending => "sent · waiting for a second search".into(),
            StandingState::Outvoted => "another result was kept".into(),
            StandingState::Agreed => match (s.others, s.checked) {
                (0, false) => "accepted".into(),
                (0, true) => "confirmed by a verifier".into(),
                (n, false) => format!(
                    "confirmed by {}",
                    plural(n.into(), "other volunteer", "other volunteers")
                ),
                (n, true) => format!(
                    "confirmed by {} and a verifier",
                    plural(n.into(), "other volunteer", "other volunteers")
                ),
            },
        }
    }

    /// The same, said in full on an opened star.
    pub fn standing_said(s: &Standing) -> String {
        match s.state {
            StandingState::Pending => "Another computer will search this star too. Your \
                                       result counts once the two agree."
                .into(),
            StandingState::Outvoted => "Other computers searched this star and got a \
                                        different result, so theirs was kept. A damaged \
                                        download or a busy computer can cause this."
                .into(),
            StandingState::Agreed => {
                let others = match s.others {
                    0 => None,
                    1 => Some(
                        "Another volunteer's computer searched this star and got the \
                               same result."
                            .to_string(),
                    ),
                    n => Some(format!(
                        "{n} other volunteers' computers searched this star and got the \
                         same result."
                    )),
                };
                match (others, s.checked) {
                    (Some(o), true) => format!("{o} A verifier searched it too and agreed."),
                    (Some(o), false) => o,
                    (None, true) => {
                        "A verifier searched this star too and got the same result.".into()
                    }
                    (None, false) => "Accepted: this campaign searches each star only once.".into(),
                }
            }
        }
    }

    /// What happened to a star's report.
    pub fn outcome(outcome: &Outcome) -> String {
        match outcome {
            Outcome::Analysed => "waiting to be sent".into(),
            Outcome::Sent => "sent".into(),
            Outcome::AlreadySent => "already sent by this computer".into(),
            Outcome::GivenBack(cause) => format!("given back: {}", given_back(cause)),
            Outcome::Dropped(cause) => format!("dropped: {}", dropped(cause)),
        }
    }

    /// Why a star was given back: the window's own words, never the
    /// command line's.
    fn given_back(cause: &GiveBackCause) -> &'static str {
        match cause {
            GiveBackCause::SavedTaskRefused(_) | GiveBackCause::RefusedTask(_) => {
                "this version does not do this kind of task"
            }
            GiveBackCause::NotKept => "this computer had no record of it",
            GiveBackCause::Unfinished { .. } => "its search did not finish",
            GiveBackCause::EngineFailed(_) => "its files could not be read",
            GiveBackCause::AnalysisFailed { .. } => "its search failed",
            GiveBackCause::NoLightCurve => "no 2-minute light curve",
            GiveBackCause::Deadline(_) => "not downloaded in time",
            GiveBackCause::BadFile(_) => "no valid light curve to download",
        }
    }

    fn dropped(cause: &DropCause) -> &'static str {
        match cause {
            DropCause::Unreadable(_) => "the saved result could not be read",
            DropCause::FailsChecks(_) => "the saved result did not pass the checks",
            DropCause::Gone => "the site no longer needed it",
            DropCause::Conflict => "the site already had another result",
            DropCause::TooLarge => "the site found the result too large",
            DropCause::Refused(_) => "the site refused the result",
            DropCause::NotKnown { .. } => "the site did not know the task",
        }
    }

    /// "6.27 days", or "single dip".
    pub fn signal_kind(signal: &Signal) -> String {
        match (signal.kind, signal.period_days) {
            (Kind::Periodic, Some(days)) => format!("every {days:.2} days"),
            (Kind::Periodic, None) => "repeating".into(),
            (Kind::SingleDip, _) if signal.on_pattern => "single dip, on the pattern".into(),
            (Kind::SingleDip, _) => "single dip".into(),
        }
    }

    /// The paragraph at the top of Signals, always.
    pub const SIGNALS_ABOUT: &str = "A signal is a pattern the search flagged. It is not a \
                                     planet: most are stars eclipsing each other, spots, or \
                                     noise of the telescope.";

    /// What the list of Signals holds.
    pub const SIGNALS_LIST: &str = "Every repeating signal and single dip in the reports this \
                                    computer sent, newest first.";

    /// Under the paragraph: the account's confirmed signals, from the
    /// site (`me.signals`).
    pub fn confirmed(signals: Option<u64>, demo: bool) -> String {
        match signals {
            Some(n) => format!(
                "Signals of your account a verifier searched again and confirmed: {}. People \
                 do not review signals yet.",
                thousands(n)
            ),
            None => format!(
                "How many signals of your account a verifier has confirmed is shown once {} \
                 answers.",
                site(demo)
            ),
        }
    }

    pub const SIGNALS_EMPTY: &str = "No signal so far. Most stars have none.";

    /// The history file could not be used.
    pub const NOT_KEPT: &str = "The history could not be written on this computer, so this \
                                list holds only what was searched since the app opened.";
}

// ------------------------------------------------------------------ wiki

/// The two groups of the side bar.
pub const GROUP_READ: &str = "Wiki";
pub const GROUP_COMPUTE: &str = "Planet search";

/// The name of a Read screen in the side bar.
pub fn place(place: &Place) -> &'static str {
    match place {
        Place::Home | Place::Subject(_) => "Home",
        Place::Search => "Search",
        Place::Saved => "Saved",
        Place::Page(_) => "Read",
    }
}

pub const BACK: &str = "Back";
pub const FORWARD: &str = "Forward";

/// The pages kept on this computer.
pub mod saved {
    use time::{OffsetDateTime, UtcOffset};

    use super::site_first;
    use crate::wiki::Failure;

    pub const ABOUT: &str = "Pages of the wiki kept on this computer, to read without a \
                             network. Each is brought up to date when you read it online.";
    pub const EMPTY: &str = "No page yet. Open a page and choose Save to keep it here.";
    pub const SAVE: &str = "Save";
    /// On the page itself, where it takes the place of "Save".
    pub const UNSAVE: &str = "Remove from Saved";
    /// Beside a page of the list.
    pub const REMOVE: &str = "Remove";
    pub const FAILED: &str = "The saved pages could not be written on this computer. The disk \
                              may be full.";

    /// "saved 22 Dec 2026, 10:49".
    pub fn on(at: OffsetDateTime, offset: UtcOffset) -> String {
        format!("saved {}", super::day_time(at, offset))
    }

    /// Over a page that is shown although the site gave no new answer.
    pub fn shown_anyway(failure: Failure, demo: bool) -> String {
        let site = site_first(demo);
        match failure {
            Failure::Offline => {
                format!("{site} cannot be reached. This is the page as it was last read.")
            }
            _ => format!("{site} gave no new answer. This is the page as it was last read."),
        }
    }
}

/// The words of the Read screens.
pub mod read {
    use super::{plural, site, site_first};
    use crate::wiki::Failure;

    pub const SUBJECTS: &str = "Subjects";
    pub const MOST_READ: &str = "Most read";
    pub const MOST_READ_NONE: &str = "No page has been read often enough yet.";
    pub const SUBJECT_EMPTY: &str = "This subject has no pages yet.";
    pub const LOADING: &str = "Loading…";
    pub const AGAIN: &str = "Try again";
    pub const SEARCH_FIELD: &str = "Search the wiki";
    pub const SEARCH_HINT: &str =
        "Type a word or a name. Results come as you type; Enter opens the first.";
    pub const SEARCHING: &str = "Searching…";

    /// Under "Most read": what the list counts.
    pub fn most_read_about(demo: bool) -> String {
        format!("The pages read most on {} in the last 30 days.", site(demo))
    }

    /// "10 pages", "1 page", "No pages yet".
    pub fn pages(count: u64) -> String {
        if count == 0 {
            "No pages yet".into()
        } else {
            plural(count, "page", "pages")
        }
    }

    pub fn search_none(query: &str) -> String {
        format!("No page matches “{query}”.")
    }

    /// "3 pages"; at the site's cap, that there may be more.
    pub fn search_count(count: usize, limit: usize) -> String {
        if count >= limit {
            format!("The first {limit} pages found. More words narrow the search.")
        } else {
            plural(count as u64, "page", "pages")
        }
    }

    pub fn no_subject(demo: bool) -> String {
        format!("{} has no subject of this name.", site_first(demo))
    }

    /// A list that could not be had; `stale` when an older one is shown.
    pub fn failed(failure: Failure, stale: bool, demo: bool) -> String {
        let why = match failure {
            Failure::Offline => format!(
                "{} could not be reached. Check the connection of this computer.",
                site_first(demo)
            ),
            Failure::Busy => format!(
                "{} asked to wait a little before the next request.",
                site_first(demo)
            ),
            Failure::Other => format!(
                "{} answered in a way this version of the app does not understand.",
                site_first(demo)
            ),
        };
        if stale {
            format!("This list may be old. {why}")
        } else {
            why
        }
    }

    /// The browser could not be opened on a page.
    pub fn not_opened(address: &str) -> String {
        format!("The browser could not be opened. The page is at {address}")
    }
}

/// The words the reader puts inside a page's own text.
pub mod reader {
    /// In place of a part of a page this version cannot draw (the plan's
    /// words, decision W1).
    pub const ONLY_ON_WEBSITE: &str = "This part is only on the website";

    /// The page on screen, on the website.
    pub const OPEN_IN_BROWSER: &str = "Open in browser";
    pub const COPY_LINK: &str = "Copy link";
    /// The answer to a link that leaves the wiki, beside the one above.
    pub const STAY: &str = "Stay here";
    /// Above the headings of the page, in the side bar.
    pub const CONTENTS: &str = "On this page";
    pub const BUILDS_ON: &str = "Builds on";
    pub const LEADS_TO: &str = "Leads to";
    pub const CITED_BY: &str = "Cited by";
    pub const NOT_FOUND: &str = "The wiki has no page here.";

    /// How long a page takes to read, as the website says it.
    pub fn min_read(minutes: u32) -> String {
        format!("{minutes} min read")
    }

    /// Before a link that leaves the wiki is followed: where it goes.
    pub fn leaves(host: &str) -> String {
        format!("This link leaves the wiki: it goes to {host}.")
    }

    /// In place of a figure that could not be had: what the page says it
    /// shows.
    pub fn figure_missing(alt: &str) -> String {
        let alt = alt.trim();
        if alt.is_empty() {
            "This figure could not be loaded.".into()
        } else {
            format!("This figure could not be loaded: {alt}")
        }
    }

    /// In place of a picture set inside a line of text, which this version
    /// does not draw there: what the page says the picture shows.
    pub fn picture(alt: &str) -> String {
        let alt = alt.trim();
        if alt.is_empty() {
            "[picture]".into()
        } else {
            format!("[picture: {alt}]")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thousands_puts_commas_every_three_digits() {
        assert_eq!(thousands(7), "7");
        assert_eq!(thousands(18_259), "18,259");
        assert_eq!(thousands(1_234_567), "1,234,567");
    }

    #[test]
    fn steps_read_in_order() {
        assert_eq!(step_name(Step::Download, Step::Search), "Downloaded");
        assert_eq!(step_name(Step::Search, Step::Search), "Searching");
        assert_eq!(step_name(Step::Send, Step::Search), "Sent");
        assert_eq!(sectors(&[12]).as_deref(), Some("sector 12"));
        assert_eq!(sectors(&[3, 4]).as_deref(), Some("sectors 3, 4"));
        assert_eq!(sectors(&[]), None);
    }

    #[test]
    fn the_code_counts_down_in_minutes_and_seconds() {
        use time::Duration;
        assert_eq!(first_run::countdown(Duration::seconds(600)), "10:00");
        assert_eq!(first_run::countdown(Duration::seconds(582)), "9:42");
        assert_eq!(first_run::countdown(Duration::seconds(-3)), "0:00");
        assert_eq!(
            first_run::code_works_for(Duration::seconds(61)),
            "The code works for 1:01 more."
        );
        assert_eq!(
            first_run::code_works_for(Duration::ZERO),
            "The code's time is over."
        );
    }

    /// The window's words for a failed link are its own: none sends the
    /// person to the command line, and none has an exclamation mark.
    #[test]
    fn flags_fit_one_short_line() {
        const ALL: [Flag; 7] = [
            Flag::OddEvenMismatch,
            Flag::SecondaryEclipse,
            Flag::VShaped,
            Flag::TooDeep,
            Flag::NearGaps,
            Flag::FewTransits,
            Flag::PhaseLocked,
        ];
        assert_eq!(flags_line(&[]), None);
        assert_eq!(
            flags_line(&[Flag::VShaped]).as_deref(),
            Some("Flag: V-shaped dips.")
        );
        assert_eq!(
            flags_line(&ALL).as_deref(),
            Some("Flags: odd and even dips differ, and 6 more.")
        );
        // Whatever the flags and their order, the line stays short enough
        // for two lines of the "Strongest signal" card, and is no verdict.
        for first in ALL {
            for n in 1..=ALL.len() {
                let mut flags = vec![first];
                flags.extend(ALL.iter().filter(|f| **f != first).take(n - 1));
                let line = flags_line(&flags).unwrap();
                assert!(line.chars().count() <= 52, "{line}");
                assert!(!line.to_lowercase().contains("planet"), "{line}");
            }
        }
    }

    #[test]
    fn link_failures_speak_the_windows_words() {
        use crate::model::LinkFailure as F;
        for failure in [
            F::Refused,
            F::Expired,
            F::Offline,
            F::TooManyDevices,
            F::NotInTest,
            F::Blocked,
            F::NotSaved,
            F::Other("the server answered 500".into()),
        ] {
            for demo in [false, true] {
                let words = format!(
                    "{} {}",
                    first_run::failure(&failure, demo),
                    first_run::failure_detail(&failure, demo).unwrap_or_default()
                );
                assert!(!words.contains("naturae-transits"), "{words}");
                assert!(!words.contains('!'), "{words}");
                // The demo build never names the real site.
                assert!(!(demo && words.contains("naturae.wiki")), "{words}");
            }
            assert!(!first_run::failure_action(&failure).is_empty());
        }
    }

    #[test]
    fn a_computer_reads_in_plain_words() {
        use time::macros::datetime;
        let now = datetime!(2026-12-13 14:00 UTC);
        let mut d = transit_protocol::AccountDevice {
            id: uuid::Uuid::nil(),
            label: "Studio".into(),
            scope: transit_protocol::Scope::Volunteer,
            platform: "macos-aarch64".into(),
            client: "naturae-desktop 0.1.0".into(),
            linked_at: datetime!(2026-12-10 09:00 UTC),
            last_used_at: now,
            this: true,
            stars_sent: 1,
            holding: 2,
        };
        assert_eq!(
            computer::computer_about(&d, time::UtcOffset::UTC),
            "Mac · Naturae app 0.1.0 · linked 10 Dec 2026"
        );
        assert_eq!(computer::computer_sent(&d), "1 star sent");
        assert_eq!(computer::computer_seen(&d, now), "Working on 2 stars");
        assert_eq!(computer::state(&d, now), computer::State::Working);
        let seen = |d: &mut transit_protocol::AccountDevice, ago: time::Duration| {
            d.last_used_at = now - ago;
            computer::computer_seen(d, now)
        };
        // Holding stars but not heard of for over 30 minutes: offline.
        assert_eq!(
            seen(&mut d, time::Duration::minutes(40)),
            "Offline · seen 40 min ago"
        );
        d.holding = 0;
        assert_eq!(
            seen(&mut d, time::Duration::minutes(2)),
            "Idle · seen just now"
        );
        assert_eq!(
            seen(&mut d, time::Duration::minutes(12)),
            "Idle · seen 12 min ago"
        );
        assert_eq!(computer::state(&d, now), computer::State::Idle);
        assert_eq!(
            seen(&mut d, time::Duration::minutes(31)),
            "Offline · seen 31 min ago"
        );
        assert_eq!(
            seen(&mut d, time::Duration::hours(3)),
            "Offline · seen 3 h ago"
        );
        assert_eq!(
            seen(&mut d, time::Duration::days(1)),
            "Offline · seen 1 day ago"
        );
        assert_eq!(computer::state(&d, now), computer::State::Offline);
        assert_eq!(computer::platform("linux-x86_64"), "Linux");
        assert_eq!(computer::platform("android-aarch64"), "Android");
        assert_eq!(computer::platform("ios-aarch64"), "iPhone or iPad");
        assert_eq!(computer::program("naturae-mobile 0.1.0"), "phone app 0.1.0");
        let mut phone = d.clone();
        phone.platform = "android-aarch64".into();
        phone.last_used_at = now;
        phone.holding = 1;
        assert_eq!(
            computer::summary(&[d.clone(), phone], now),
            "2 devices · 1 working now"
        );
        assert_eq!(
            computer::summary(std::slice::from_ref(&d), now),
            "1 device · none working now"
        );
        assert_eq!(computer::platform("plan9"), "plan9");
        assert_eq!(
            computer::program("naturae-transits 0.2.0"),
            "command line 0.2.0"
        );
        assert_eq!(computer::program("other"), "other");
    }
}

//! Every sentence the person reads, in one place (D15), so a translation
//! can be added later. Words follow the plan's rules: *signal*, never
//! *planet found*; no score, no exclamation marks.

use time::{OffsetDateTime, UtcOffset};

use crate::brand::PRODUCT_NAME;
use transit_core::Flag;
use transit_protocol::{CampaignProgress, MeResponse};

use crate::model::{Count, Link, Model, Source, Status, Step};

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
fn site_first(demo: bool) -> &'static str {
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
        Status::Paused => "Paused",
        Status::WaitingForStar { .. } => "Waiting for a star",
        Status::Offline { .. } => "Offline",
        Status::Held { .. } => "Waiting",
        Status::ComputeOff => "Paused by the site",
        Status::UpdateNeeded(_) => "Update needed",
        Status::Disconnected => "Disconnected",
        Status::NotInTest | Status::Blocked | Status::TooManyDevices => "Stopped",
        Status::Busy => "Busy",
        Status::NotConnected => "Not connected",
        Status::Error(_) => "Stopped",
    }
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
        Status::WaitingForStar { next } => format!(
            "No star for this computer right now. Asking again at {}.",
            at(*next)
        ),
        Status::Offline { next } => format!(
            "{first} cannot be reached. Trying again at {}. Finished work is kept.",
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
        Status::NotConnected => format!(
            "This computer is not connected to a {site} account. Connecting from this \
             window comes in a later version of {PRODUCT_NAME}; until then the command line \
             connects it: naturae-transits link"
        ),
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
            transit_core::ALGORITHM
        )),
        Status::Error(text) => Some(text.clone()),
        _ => None,
    }
}

/// Why no star comes, from the site's last answer about the account
/// (`me`): what the account sent and what of it waits for another copy.
/// It never says every star is finished unless every open campaign has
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
    const REST: &str = "Each star goes to an account only once, so the rest may be with \
                        other volunteers.";
    let searched = me.stars_analysed;
    if searched == 0 {
        return Some("The stars still open may be with other volunteers for now.".into());
    }
    let sent = format!(
        "Your account has sent results for {}",
        plural(searched, "star", "stars")
    );
    let first = match me.results_pending {
        0 if searched == 1 => {
            format!("{sent}, and it has been compared with another volunteer's copy.")
        }
        0 => format!("{sent}, and each has been compared with another volunteer's copy."),
        waiting => format!(
            "{sent}; {} of them wait for another volunteer's copy before they count.",
            thousands(waiting)
        ),
    };
    Some(format!("{first} {REST}"))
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
        "Confirmed: the copies of different volunteers matched. Counts everyone's work.",
    )
}

/// The button next to the pill, if any.
pub fn action(status: &Status) -> Option<&'static str> {
    match status {
        Status::Pausing | Status::NotConnected | Status::UpdateNeeded(_) => None,
        Status::Paused => Some("Resume"),
        s if s.is_running() => Some("Pause"),
        _ => Some("Try again"),
    }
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
}

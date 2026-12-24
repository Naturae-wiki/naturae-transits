//! What the work loop tells its front end, as typed events, and the errors
//! that end it. The command line prints each event's [`Event::line`], which
//! is the very line it printed before events existed; the desktop app turns
//! the same events into screens and builds its own words from the variants.
//!
//! Every text inside an event that came from the site, a file or an error is
//! already made safe to show (`api::plain`). No event holds a token.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use time::OffsetDateTime;
use transit_protocol::{ReleaseReason, Role};
use uuid::Uuid;

/// One thing the work loop did or saw. Sent to `work::Hooks::observer`, on
/// the loop's thread, in the order it happened.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The state folder was read at start: `held` assignments are in hand,
    /// `waiting` finished results wait to be sent, and `lost_claim` says the
    /// previous run stopped around a claim. Silent on the command line (the
    /// lines about what was found come as [`Event::Note`] and
    /// [`Event::GaveBack`] before it).
    Recovered {
        held: usize,
        waiting: usize,
        lost_claim: bool,
    },
    /// The site gave this computer a star, and it is saved in the state.
    Claimed { id: Uuid, tic: u64, task: TaskBrief },
    /// The site has no star to give. `ending`: the run ends (`--no-wait`)
    /// instead of asking again after `retry_in`.
    NoStar { retry_in: Duration, ending: bool },
    /// The light curves of a star are about to be downloaded (once per
    /// try). Silent on the command line.
    Downloading {
        id: Uuid,
        tic: u64,
        sectors: Vec<u16>,
    },
    /// The light curves were downloaded, checked and hashed: `files` holds
    /// the very bytes the engine gets, by sector; `bytes` is their total
    /// size; `missing` the sectors with no light curve. The loop deletes its
    /// own copy after the analysis, so a front end that wants to draw the
    /// curve keeps these.
    Downloaded {
        id: Uuid,
        tic: u64,
        files: Vec<(u16, Arc<[u8]>)>,
        bytes: u64,
        missing: Vec<u16>,
    },
    /// The engine is about to run on this star; `attempt` counts this try
    /// (at most two before the star is given back). Silent on the command
    /// line.
    Searching { id: Uuid, tic: u64, attempt: u32 },
    /// The report is written to disk and passed this program's own check:
    /// `report` is the canonical JSON that is sent, byte for byte.
    Analysed {
        id: Uuid,
        tic: u64,
        wall_seconds: f64,
        signals: usize,
        report: Arc<str>,
        experimental: bool,
    },
    /// The site took the result.
    Sent {
        id: Uuid,
        tic: u64,
        status: ReceiptKind,
    },
    /// The star is given back to the site (`reason` is what the site is
    /// told; `why` what the volunteer is told).
    GaveBack {
        id: Uuid,
        tic: u64,
        reason: ReleaseReason,
        why: GiveBackCause,
    },
    /// A finished result is dropped: the site no longer wants it, or it
    /// cannot be sent. `tic` is `None` when the result could not be read.
    Dropped {
        id: Uuid,
        tic: Option<u64>,
        why: DropCause,
    },
    /// Something failed; the loop waits `seconds` before going on.
    Waiting { why: WaitReason, seconds: u64 },
    /// Computing is switched off on the site. `ending`: the run ends (it has
    /// a limit, or `--no-wait`); otherwise it waits until it is back.
    ComputeOff { ending: bool },
    /// Computing is back on the site after [`Event::ComputeOff`].
    ComputeBack,
    /// The loop saw the stop flag. `after_current`: an analysis is running
    /// and the loop ends when it is done (the attempt does not count).
    Stopping { after_current: bool },
    /// Any other line, printed as is.
    Note(String),
}

/// What a front end needs to know of the task in hand.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskBrief {
    /// The engine the task is for: which search it belongs to
    /// ([`crate::searches::of_family`]). Empty in an old recording.
    pub engine: String,
    /// The campaign's name, as the site sent it.
    pub campaign: String,
    pub sectors: Vec<u16>,
    pub deadline: OffsetDateTime,
    pub experimental: bool,
    pub role: Role,
}

/// Why the loop waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WaitReason {
    /// The site or the bucket could not be reached.
    Network,
    /// The site answered with this error status.
    Server(u16),
    /// The site asked this computer to slow down (429).
    RateLimited,
    /// Anything else: a star that could not be done (no light curve, a bad
    /// file, the engine failed, a task this program refuses).
    Unknown,
}

/// How the site took a result.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReceiptKind {
    Accepted,
    /// It already had this very result from this computer.
    Duplicate,
}

/// Why a star is given back, in the words the command line uses.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GiveBackCause {
    /// A task saved by an earlier run no longer passes the rules.
    SavedTaskRefused(String),
    /// The site counts it as held here, and this computer has no record.
    NotKept,
    /// A new task this program refuses.
    RefusedTask(String),
    /// Its analysis did not finish this many times.
    Unfinished { times: u32 },
    /// The engine could not read the files.
    EngineFailed(String),
    /// The analysis panicked this many times.
    AnalysisFailed { times: u32 },
    /// No 2-minute light curve in any of its sectors.
    NoLightCurve,
    /// It could not be downloaded before its deadline.
    Deadline(String),
    /// No valid light curve could be downloaded.
    BadFile(String),
}

/// Why a finished result is dropped, in the words the command line uses.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DropCause {
    /// The saved file cannot be read; it is kept as `.refused`.
    Unreadable(String),
    /// The saved file fails the protocol's checks (this code); kept as
    /// `.refused` and the star given back.
    FailsChecks(String),
    /// The site no longer wants it (410).
    Gone,
    /// The site already has a different result (409); kept as `.conflict`.
    Conflict,
    /// The site found it too large (413).
    TooLarge,
    /// The site refused it (422) for this reason; kept as `.refused`.
    Refused(String),
    /// The site did not know the assignment this many times while
    /// computing was on.
    NotKnown { times: u32 },
}

impl Event {
    /// The line the command line prints for this event; `None` for the
    /// events it does not print.
    pub fn line(&self) -> Option<String> {
        Some(match self {
            Event::Recovered { .. } | Event::Downloading { .. } | Event::Searching { .. } => {
                return None;
            }
            Event::Claimed { tic, task, .. } => format!(
                "claimed TIC {tic} (sectors {}) for {}",
                task.sectors
                    .iter()
                    .map(u16::to_string)
                    .collect::<Vec<_>>()
                    .join(", "),
                crate::api::plain(&task.campaign)
            ),
            Event::NoStar { ending: true, .. } => {
                "no star to search right now; ending (--no-wait)".to_string()
            }
            Event::NoStar { retry_in, .. } => format!(
                "no star to search right now; asking again in {}",
                minutes(retry_in.as_secs())
            ),
            Event::Downloaded { files, bytes, .. } => format!(
                "downloaded {}, {:.1} MB",
                plural(files.len(), "file", "files"),
                *bytes as f64 / 1e6
            ),
            Event::Analysed {
                tic,
                wall_seconds,
                signals,
                experimental,
                ..
            } => format!(
                "analysed TIC {tic} in {wall_seconds:.1} s: {}{}",
                match signals {
                    0 => "no signal".to_string(),
                    n => plural(*n, "signal", "signals"),
                },
                if *experimental {
                    " (experimental engine, not candidates)"
                } else {
                    " (not reviewed yet)"
                }
            ),
            Event::Sent { tic, .. } => format!("sent result for TIC {tic}"),
            Event::GaveBack { tic, why, .. } => match why {
                GiveBackCause::SavedTaskRefused(why) => {
                    format!("dropping a saved task for TIC {tic}: {why}")
                }
                GiveBackCause::NotKept => format!(
                    "giving back TIC {tic}: the site counts it as held by this computer, but \
                     this computer has no record of it (an earlier run stopped before keeping it)"
                ),
                GiveBackCause::RefusedTask(why) => format!("gave back TIC {tic}: {why}"),
                GiveBackCause::Unfinished { times } => format!(
                    "the analysis of TIC {tic} did not finish {}: the program crashed, was \
                     stopped or the engine failed; giving the star back",
                    plural(*times as usize, "time", "times")
                ),
                GiveBackCause::EngineFailed(why) => {
                    format!("the engine could not read the files of TIC {tic}: {why}")
                }
                GiveBackCause::AnalysisFailed { times } => format!(
                    "the analysis of TIC {tic} failed {}; giving the star back",
                    plural(*times as usize, "time", "times")
                ),
                GiveBackCause::NoLightCurve => format!(
                    "TIC {tic} has no 2-minute light curve in any of its sectors; giving it back"
                ),
                GiveBackCause::Deadline(why) => format!(
                    "could not download TIC {tic} before its deadline ({why}); giving it back"
                ),
                GiveBackCause::BadFile(why) => format!(
                    "could not get a valid light curve for TIC {tic}: {why}; giving it back"
                ),
            },
            Event::Dropped { id, tic, why } => {
                let star = star(*tic, *id);
                match why {
                    DropCause::Unreadable(why) => {
                        format!("a saved result cannot be read ({why}); keeping it as .refused")
                    }
                    DropCause::FailsChecks(code) => format!(
                        "a saved result for {star} fails the checks ({code}); keeping it as \
                         .refused"
                    ),
                    DropCause::Gone => {
                        format!("the site no longer wants the result for {star}; dropped it")
                    }
                    DropCause::Conflict => format!(
                        "the site already has a different result for {star}; kept the file as \
                         .conflict"
                    ),
                    DropCause::TooLarge => {
                        format!("the site found the result for {star} too large; dropped it")
                    }
                    DropCause::Refused(reason) => format!(
                        "the site refused the result for {star} ({reason}); this is a bug in \
                         this program; kept the file as .refused"
                    ),
                    DropCause::NotKnown { times } => format!(
                        "the site does not know the assignment of {star} ({times} times, while \
                         computing is on there); dropped the result"
                    ),
                }
            }
            Event::Waiting { seconds, .. } => format!(
                "could not go on just now; trying again in {}",
                minutes(*seconds)
            ),
            Event::ComputeOff { ending: true } => {
                "computing is switched off on naturae.wiki at the moment; nothing more is taken \
                 and the finished work is kept here. Try again later."
                    .to_string()
            }
            Event::ComputeOff { ending: false } => {
                "Computing is paused on naturae.wiki; waiting".to_string()
            }
            Event::ComputeBack => "Computing is back on naturae.wiki; going on".to_string(),
            Event::Stopping {
                after_current: false,
            } => "stopping; the work in progress is saved for the next start".to_string(),
            Event::Stopping {
                after_current: true,
            } => "stopping after the current analysis (Ctrl-C again to stop now)".to_string(),
            Event::Note(line) => line.clone(),
        })
    }
}

/// `90 seconds`, `2 minutes`, `1.5 hours`.
pub(crate) fn minutes(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{:.1} hours", seconds as f64 / 3600.0)
    } else if seconds >= 90 {
        format!("{} minutes", seconds.div_ceil(60))
    } else {
        format!("{seconds} seconds")
    }
}

/// `1 star`, `2 stars`.
pub(crate) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

/// `TIC 261136679`, or the assignment id when the star is unknown.
pub(crate) fn star(tic: Option<u64>, id: Uuid) -> String {
    match tic {
        Some(tic) => format!("TIC {tic}"),
        None => format!("assignment {id}"),
    }
}

/// Why the work loop ended with an error. The command line prints its
/// `Display`, which is the text it printed before this type existed (and
/// which names the command line's own commands); the desktop app shows its
/// own words, chosen from the variant.
#[derive(Debug)]
pub enum LoopError {
    /// The site needs another version of this program (426, or 409
    /// `engine_mismatch`, or a task for another engine): the command line's
    /// exit code 3. The text says which versions.
    UpdateRequired(String),
    /// The site no longer knows this computer's token (401).
    Disconnected,
    /// The account is not in the closed test (403 `not_in_test`).
    NotInTest,
    /// The account is blocked from volunteer computing (403 `blocked`).
    Blocked,
    /// The account has too many computers (409 `too_many_devices`); the
    /// text is the site's answer.
    TooManyDevices(String),
    /// Another work loop holds the lock of this state folder.
    Busy,
    /// Anything else.
    Other(anyhow::Error),
}

impl fmt::Display for LoopError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoopError::UpdateRequired(text) | LoopError::TooManyDevices(text) => f.write_str(text),
            LoopError::Disconnected => {
                f.write_str("This computer is no longer connected: run `naturae link`")
            }
            LoopError::NotInTest => {
                f.write_str("Volunteer computing is not open to this account yet (closed test)")
            }
            LoopError::Blocked => f.write_str("This account is blocked from volunteer computing"),
            LoopError::Busy => {
                f.write_str("another `naturae work` is running with this state directory")
            }
            // As the error itself, `{:#}` included.
            LoopError::Other(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for LoopError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            LoopError::Other(error) => error.source(),
            _ => None,
        }
    }
}

impl LoopError {
    /// The error as the command line had it before this type: the same
    /// text, the same chain, and `api::UpdateRequired` for exit code 3.
    pub fn into_anyhow(self) -> anyhow::Error {
        match self {
            LoopError::Other(error) => error,
            LoopError::UpdateRequired(text) => anyhow::Error::new(crate::api::UpdateRequired(text)),
            typed => anyhow::Error::new(typed),
        }
    }

    /// The typed error an error of the loop stands for: one made by
    /// [`LoopError::into_anyhow`] (with no context added) gives its variant
    /// back; anything else is [`LoopError::Other`].
    pub(crate) fn from_anyhow(error: anyhow::Error) -> Self {
        if error.chain().count() != 1 {
            return LoopError::Other(error);
        }
        let error = match error.downcast::<LoopError>() {
            Ok(typed) => return typed,
            Err(error) => error,
        };
        match error.downcast::<crate::api::UpdateRequired>() {
            Ok(update) => LoopError::UpdateRequired(update.0),
            Err(error) => LoopError::Other(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> Uuid {
        Uuid::parse_str("5a1e0000-0000-4000-8000-000000000001").unwrap()
    }

    fn brief(sectors: &[u16], campaign: &str) -> TaskBrief {
        TaskBrief {
            engine: transit_core::ALGORITHM.into(),
            campaign: campaign.into(),
            sectors: sectors.to_vec(),
            deadline: OffsetDateTime::UNIX_EPOCH,
            experimental: true,
            role: Role::Copy,
        }
    }

    fn gave_back(why: GiveBackCause) -> Event {
        Event::GaveBack {
            id: id(),
            tic: 261136679,
            reason: ReleaseReason::BadFile,
            why,
        }
    }

    fn dropped(tic: Option<u64>, why: DropCause) -> Event {
        Event::Dropped { id: id(), tic, why }
    }

    /// Each typed event prints exactly the line the loop printed before
    /// events existed (copied from the `say` calls of `work.rs` at commit
    /// 2e5516b, with sample values). The end-to-end scenarios grep these.
    #[test]
    fn lines_are_unchanged() {
        let curve: Arc<[u8]> = Arc::from(vec![0u8; 3].into_boxed_slice());
        let rows: Vec<(Event, Option<&str>)> = vec![
            (
                Event::Recovered {
                    held: 1,
                    waiting: 2,
                    lost_claim: true,
                },
                None,
            ),
            (
                Event::Claimed {
                    id: id(),
                    tic: 261136679,
                    task: brief(&[1], "known-planets-test-1"),
                },
                Some("claimed TIC 261136679 (sectors 1) for known-planets-test-1"),
            ),
            (
                Event::Claimed {
                    id: id(),
                    tic: 261136679,
                    task: brief(&[1, 2], "a\u{1b}[2Jb"),
                },
                Some("claimed TIC 261136679 (sectors 1, 2) for a[2Jb"),
            ),
            (
                Event::NoStar {
                    retry_in: Duration::from_secs(900),
                    ending: false,
                },
                Some("no star to search right now; asking again in 15 minutes"),
            ),
            (
                Event::NoStar {
                    retry_in: Duration::from_secs(21_600),
                    ending: false,
                },
                Some("no star to search right now; asking again in 6.0 hours"),
            ),
            (
                Event::NoStar {
                    retry_in: Duration::from_secs(900),
                    ending: true,
                },
                Some("no star to search right now; ending (--no-wait)"),
            ),
            (
                Event::Downloading {
                    id: id(),
                    tic: 261136679,
                    sectors: vec![1],
                },
                None,
            ),
            (
                Event::Downloaded {
                    id: id(),
                    tic: 261136679,
                    files: vec![(1, Arc::clone(&curve))],
                    bytes: 2_039_040,
                    missing: Vec::new(),
                },
                Some("downloaded 1 file, 2.0 MB"),
            ),
            (
                Event::Downloaded {
                    id: id(),
                    tic: 261136679,
                    files: vec![(1, Arc::clone(&curve)), (2, curve)],
                    bytes: 4_078_080,
                    missing: vec![3],
                },
                Some("downloaded 2 files, 4.1 MB"),
            ),
            (
                Event::Searching {
                    id: id(),
                    tic: 261136679,
                    attempt: 1,
                },
                None,
            ),
            (
                Event::Analysed {
                    id: id(),
                    tic: 261136679,
                    wall_seconds: 3.12,
                    signals: 5,
                    report: Arc::from("{}"),
                    experimental: true,
                },
                Some(
                    "analysed TIC 261136679 in 3.1 s: 5 signals (experimental engine, not \
                     candidates)",
                ),
            ),
            (
                Event::Analysed {
                    id: id(),
                    tic: 261136679,
                    wall_seconds: 0.96,
                    signals: 1,
                    report: Arc::from("{}"),
                    experimental: false,
                },
                Some("analysed TIC 261136679 in 1.0 s: 1 signal (not reviewed yet)"),
            ),
            (
                Event::Analysed {
                    id: id(),
                    tic: 261136679,
                    wall_seconds: 2.0,
                    signals: 0,
                    report: Arc::from("{}"),
                    experimental: true,
                },
                Some(
                    "analysed TIC 261136679 in 2.0 s: no signal (experimental engine, not \
                     candidates)",
                ),
            ),
            (
                Event::Sent {
                    id: id(),
                    tic: 261136679,
                    status: ReceiptKind::Accepted,
                },
                Some("sent result for TIC 261136679"),
            ),
            (
                Event::Sent {
                    id: id(),
                    tic: 261136679,
                    status: ReceiptKind::Duplicate,
                },
                Some("sent result for TIC 261136679"),
            ),
            (
                gave_back(GiveBackCause::SavedTaskRefused(
                    "it needs engine transit-core 9.9.9".into(),
                )),
                Some("dropping a saved task for TIC 261136679: it needs engine transit-core 9.9.9"),
            ),
            (
                gave_back(GiveBackCause::NotKept),
                Some(
                    "giving back TIC 261136679: the site counts it as held by this computer, but \
                     this computer has no record of it (an earlier run stopped before keeping it)",
                ),
            ),
            (
                gave_back(GiveBackCause::RefusedTask(
                    "its parameters are not this program's own".into(),
                )),
                Some("gave back TIC 261136679: its parameters are not this program's own"),
            ),
            (
                gave_back(GiveBackCause::Unfinished { times: 2 }),
                Some(
                    "the analysis of TIC 261136679 did not finish 2 times: the program crashed, \
                     was stopped or the engine failed; giving the star back",
                ),
            ),
            (
                gave_back(GiveBackCause::EngineFailed(
                    "no sector could be analysed".into(),
                )),
                Some(
                    "the engine could not read the files of TIC 261136679: no sector could be analysed",
                ),
            ),
            (
                gave_back(GiveBackCause::AnalysisFailed { times: 2 }),
                Some("the analysis of TIC 261136679 failed 2 times; giving the star back"),
            ),
            (
                gave_back(GiveBackCause::AnalysisFailed { times: 1 }),
                Some("the analysis of TIC 261136679 failed 1 time; giving the star back"),
            ),
            (
                gave_back(GiveBackCause::NoLightCurve),
                Some(
                    "TIC 261136679 has no 2-minute light curve in any of its sectors; giving it \
                     back",
                ),
            ),
            (
                gave_back(GiveBackCause::Deadline("network error: down".into())),
                Some(
                    "could not download TIC 261136679 before its deadline (network error: down); \
                     giving it back",
                ),
            ),
            (
                gave_back(GiveBackCause::BadFile("not a FITS file".into())),
                Some(
                    "could not get a valid light curve for TIC 261136679: not a FITS file; giving \
                     it back",
                ),
            ),
            (
                dropped(None, DropCause::Unreadable("expected value".into())),
                Some("a saved result cannot be read (expected value); keeping it as .refused"),
            ),
            (
                dropped(Some(261136679), DropCause::FailsChecks("bad_digest".into())),
                Some(
                    "a saved result for TIC 261136679 fails the checks (bad_digest); keeping it \
                     as .refused",
                ),
            ),
            (
                dropped(None, DropCause::FailsChecks("bad_digest".into())),
                Some(
                    "a saved result for assignment 5a1e0000-0000-4000-8000-000000000001 fails \
                     the checks (bad_digest); keeping it as .refused",
                ),
            ),
            (
                dropped(Some(261136679), DropCause::Gone),
                Some("the site no longer wants the result for TIC 261136679; dropped it"),
            ),
            (
                dropped(Some(261136679), DropCause::Conflict),
                Some(
                    "the site already has a different result for TIC 261136679; kept the file as \
                     .conflict",
                ),
            ),
            (
                dropped(Some(261136679), DropCause::TooLarge),
                Some("the site found the result for TIC 261136679 too large; dropped it"),
            ),
            (
                dropped(Some(261136679), DropCause::Refused("wrong_params".into())),
                Some(
                    "the site refused the result for TIC 261136679 (wrong_params); this is a bug \
                     in this program; kept the file as .refused",
                ),
            ),
            (
                dropped(Some(261136679), DropCause::NotKnown { times: 3 }),
                Some(
                    "the site does not know the assignment of TIC 261136679 (3 times, while \
                     computing is on there); dropped the result",
                ),
            ),
            (
                Event::Waiting {
                    why: WaitReason::Network,
                    seconds: 30,
                },
                Some("could not go on just now; trying again in 30 seconds"),
            ),
            (
                Event::Waiting {
                    why: WaitReason::Server(503),
                    seconds: 90,
                },
                Some("could not go on just now; trying again in 2 minutes"),
            ),
            (
                Event::Waiting {
                    why: WaitReason::RateLimited,
                    seconds: 3600,
                },
                Some("could not go on just now; trying again in 1.0 hours"),
            ),
            (
                Event::Waiting {
                    why: WaitReason::Unknown,
                    seconds: 5,
                },
                Some("could not go on just now; trying again in 5 seconds"),
            ),
            (
                Event::ComputeOff { ending: false },
                Some("Computing is paused on naturae.wiki; waiting"),
            ),
            (
                Event::ComputeOff { ending: true },
                Some(
                    "computing is switched off on naturae.wiki at the moment; nothing more is \
                     taken and the finished work is kept here. Try again later.",
                ),
            ),
            (
                Event::ComputeBack,
                Some("Computing is back on naturae.wiki; going on"),
            ),
            (
                Event::Stopping {
                    after_current: false,
                },
                Some("stopping; the work in progress is saved for the next start"),
            ),
            (
                Event::Stopping {
                    after_current: true,
                },
                Some("stopping after the current analysis (Ctrl-C again to stop now)"),
            ),
            (
                Event::Note(
                    "could not tell the site; it takes the star back at its deadline".into(),
                ),
                Some("could not tell the site; it takes the star back at its deadline"),
            ),
        ];
        for (event, line) in rows {
            assert_eq!(event.line().as_deref(), line, "{event:?}");
        }
    }

    #[test]
    fn loop_errors_print_as_before() {
        let rows = [
            (
                LoopError::Disconnected,
                "This computer is no longer connected: run `naturae link`",
            ),
            (
                LoopError::Blocked,
                "This account is blocked from volunteer computing",
            ),
            (
                LoopError::NotInTest,
                "Volunteer computing is not open to this account yet (closed test)",
            ),
            (
                LoopError::Busy,
                "another `naturae work` is running with this state directory",
            ),
            (
                LoopError::TooManyDevices("the server answered 409 (TooManyDevices)".into()),
                "the server answered 409 (TooManyDevices)",
            ),
            (
                LoopError::UpdateRequired("Update naturae.".into()),
                "Update naturae.",
            ),
        ];
        for (error, text) in rows {
            assert_eq!(error.to_string(), text);
            // The command line prints `{:?}` of the anyhow error.
            assert_eq!(format!("{:?}", error.into_anyhow()), text);
        }
    }

    #[test]
    fn loop_errors_survive_the_way_through_anyhow() {
        let update = LoopError::UpdateRequired("x".into()).into_anyhow();
        assert!(
            update
                .downcast_ref::<crate::api::UpdateRequired>()
                .is_some()
        );
        assert!(matches!(
            LoopError::from_anyhow(update),
            LoopError::UpdateRequired(t) if t == "x"
        ));
        assert!(matches!(
            LoopError::from_anyhow(LoopError::Busy.into_anyhow()),
            LoopError::Busy
        ));
        // An error with context added is not taken apart: its text stays whole.
        let wrapped = LoopError::Busy.into_anyhow().context("while starting");
        let other = LoopError::from_anyhow(wrapped);
        assert!(matches!(other, LoopError::Other(_)));
        assert_eq!(
            format!("{other:#}"),
            "while starting: another `naturae work` is running with this state \
             directory"
        );
        let plain = LoopError::from_anyhow(anyhow::anyhow!("a"));
        assert_eq!(format!("{:?}", plain.into_anyhow()), "a");
    }
}

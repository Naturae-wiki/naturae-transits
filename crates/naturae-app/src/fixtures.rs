//! Screens built from a recorded run, for screenshots and tests: the
//! events of `tests/fixtures/events/three-stars.jsonl` (written by the
//! end-to-end scenario `e2e_library_drives_the_loop`) replayed into a
//! [`Model`], up to the moment a state needs, plus the few events a run of
//! three stars does not have (a pause, computing switched off, an error).
//! No clock, no network: the same state gives the same screen.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use naturae_client::events::{Event, LoopError, WaitReason};
use naturae_client::record::{Record, Recorded};
use naturae_client::work::Summary;
use time::{Duration, OffsetDateTime, UtcOffset};
use transit_protocol::MeResponse;

use crate::model::Model;

/// The recorded run, as the repository holds it.
pub const EVENTS: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/events/three-stars.jsonl"
);

/// The states a screenshot can show, with what each one is.
pub const STATES: [(&str, &str); 13] = [
    ("not-connected", "no token on this computer"),
    (
        "first-star",
        "the first star is being downloaded; none finished yet",
    ),
    (
        "downloading",
        "a star finished; the next one is being downloaded",
    ),
    (
        "searching",
        "a star finished; the next one is being searched",
    ),
    ("signals", "the last finished star has signals"),
    ("no-signal", "the last finished star has none"),
    (
        "waiting",
        "the site has no star to give; the last one stays",
    ),
    ("paused", "paused by the person"),
    ("compute-off", "computing is switched off on the site"),
    ("offline", "the site cannot be reached"),
    ("update-needed", "the site needs a newer version"),
    ("error", "something else stopped the work"),
    ("demo", "as searching, in the demo build"),
];

/// The recorded run and the account's counts after it.
pub struct Recording {
    pub records: Vec<Record>,
    pub me: MeResponse,
}

impl Recording {
    /// Reads `<events>` and the `me` file next to it
    /// (`three-stars.jsonl` and `three-stars.me.json`).
    pub fn load(events: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(events)
            .map_err(|e| anyhow::anyhow!("reading {}: {e}", events.display()))?;
        let records = Record::parse_lines(&text)?;
        let me_path = me_path(events);
        let me_text = std::fs::read_to_string(&me_path)
            .map_err(|e| anyhow::anyhow!("reading {}: {e}", me_path.display()))?;
        let me = serde_json::from_str(&me_text)
            .map_err(|e| anyhow::anyhow!("reading {}: {e}", me_path.display()))?;
        Ok(Self { records, me })
    }

    /// The recording of the repository.
    pub fn repository() -> anyhow::Result<Self> {
        Self::load(Path::new(EVENTS))
    }

    /// The events, with the light-curve bytes left out (nothing here draws
    /// a curve yet).
    pub fn events(&self) -> Vec<(OffsetDateTime, Event)> {
        self.records
            .iter()
            .map(|r| (r.at, r.event(&|_| None)))
            .collect()
    }
}

fn me_path(events: &Path) -> PathBuf {
    let name = events
        .file_name()
        .and_then(|n| n.to_str())
        .and_then(|n| n.strip_suffix(".jsonl"))
        .unwrap_or("events");
    events.with_file_name(format!("{name}.me.json"))
}

/// The index just after the `n`-th (from 0) record of `kind` with the
/// assignment of the `star`-th claim (from 0), or of any star.
fn after(records: &[Record], kind: &str, star: Option<usize>, n: usize) -> usize {
    let mut claims = Vec::new();
    for r in records {
        if let Recorded::Claimed { id, .. } = &r.event {
            claims.push(*id);
        }
    }
    let id_of = |r: &Record| match &r.event {
        Recorded::Claimed { id, .. }
        | Recorded::Downloading { id, .. }
        | Recorded::Downloaded { id, .. }
        | Recorded::Searching { id, .. }
        | Recorded::Analysed { id, .. }
        | Recorded::Sent { id, .. } => Some(*id),
        _ => None,
    };
    let kind_of = |r: &Record| {
        serde_json::to_value(&r.event)
            .ok()
            .and_then(|v| v["kind"].as_str().map(str::to_string))
    };
    records
        .iter()
        .enumerate()
        .filter(|(_, r)| kind_of(r).as_deref() == Some(kind))
        .filter(|(_, r)| star.is_none_or(|s| id_of(r) == claims.get(s).copied()))
        .nth(n)
        .map_or(records.len(), |(i, _)| i + 1)
}

/// Replays `events` into `model`.
pub fn replay(model: &mut Model, events: &[(OffsetDateTime, Event)]) {
    for (at, event) in events {
        model.apply(event, *at);
    }
}

/// The model of a named state (see [`STATES`]).
pub fn model(state: &str, recording: &Recording) -> Result<Model, String> {
    let records = &recording.records;
    let events = recording.events();
    let start = records.first().map(|r| r.at).ok_or("an empty recording")?;
    let mut model = Model::new(start, UtcOffset::UTC, state == "demo");
    // Everything but the final "no star, ending" of the recorded run, which
    // used --no-wait.
    let whole = &events[..events.len() - 1];
    let end = whole.last().map(|(at, _)| *at).unwrap_or(start);
    let later = |model: &mut Model, at: OffsetDateTime| model.tick(at + Duration::seconds(30));
    let me = || recording.me.clone();
    // The app asks the site about the account as it starts, before the
    // first star: the recorded answer, as it was before this run.
    if state != "not-connected" {
        let mut first = me();
        first.stars_analysed = 0;
        first.results_pending = 0;
        first.signals = 0;
        first.live.clear();
        for campaign in &mut first.campaigns {
            campaign.done = 0;
        }
        model.me_arrived(first);
    }
    match state {
        "not-connected" => model.not_connected(),
        "first-star" => replay(
            &mut model,
            &events[..after(records, "downloading", Some(0), 0)],
        ),
        "downloading" | "searching" | "demo" => {
            let kind = if state == "downloading" {
                "downloading"
            } else {
                "searching"
            };
            let upto = after(records, kind, Some(1), 0);
            replay(&mut model, &events[..upto]);
        }
        "signals" => {
            let upto = after(records, "sent", Some(0), 0);
            replay(&mut model, &events[..upto]);
            later(&mut model, events[upto - 1].0);
        }
        "no-signal" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
        }
        "waiting" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
            let at = model.now;
            model.apply(
                &Event::NoStar {
                    retry_in: std::time::Duration::from_secs(14 * 60),
                    ending: false,
                },
                at,
            );
        }
        "paused" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
            model.pause_asked();
            model.loop_ended(&Ok(Summary::default()));
        }
        "compute-off" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
            let at = model.now;
            model.apply(&Event::ComputeOff { ending: false }, at);
        }
        "offline" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
            let at = model.now;
            model.apply(
                &Event::Waiting {
                    why: WaitReason::Network,
                    seconds: 240,
                },
                at,
            );
        }
        "update-needed" | "error" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
            let error = if state == "error" {
                LoopError::Other(anyhow::anyhow!(
                    "writing the state folder: Permission denied (os error 13)"
                ))
            } else {
                LoopError::UpdateRequired(format!(
                    "This server needs engine transit-core 9.9.9; this program has {}.",
                    transit_core::ALGORITHM
                ))
            };
            model.loop_ended(&Err(Arc::new(error)));
        }
        other => return Err(format!("no state named {other}")),
    }
    Ok(model)
}

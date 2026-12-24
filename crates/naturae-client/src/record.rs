//! Events written down, one JSON object per line, so a front end can be
//! built and tested on what a real run did, without a site or a bucket.
//!
//! A [`Record`] is an [`Event`] with the time it was seen. The light-curve
//! bytes of [`Event::Downloaded`] are not kept: each file is written as its
//! sector, its SHA-256 and its size. Everything else is kept as it was,
//! the report included. No event holds a token, so no record does.
//!
//! The end-to-end harness writes these files
//! (`crates/naturae-app/tests/fixtures/events/*.jsonl`); the desktop app's
//! tests read them back with [`Record::event`].

use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use transit_protocol::{ReleaseReason, Role, sha256_hex};
use uuid::Uuid;

use crate::events::{DropCause, Event, GiveBackCause, ReceiptKind, TaskBrief, WaitReason};

/// One event and when it was seen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub event: Recorded,
}

/// A light-curve file of [`Event::Downloaded`], without its bytes.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecordedFile {
    pub sector: u16,
    /// Lower-case hex SHA-256 of the file.
    pub sha256: String,
    pub bytes: u64,
}

/// [`Event`] in a form that can be written down. The fields are the
/// event's own, but for the ones named here.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Recorded {
    Recovered {
        held: usize,
        waiting: usize,
        lost_claim: bool,
    },
    /// The task brief, flattened.
    Claimed {
        id: Uuid,
        tic: u64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        engine: String,
        campaign: String,
        sectors: Vec<u16>,
        #[serde(with = "time::serde::rfc3339")]
        deadline: OffsetDateTime,
        experimental: bool,
        role: Role,
    },
    NoStar {
        /// `retry_in`, in milliseconds.
        retry_in_ms: u64,
        ending: bool,
    },
    Downloading {
        id: Uuid,
        tic: u64,
        sectors: Vec<u16>,
    },
    /// The files without their bytes.
    Downloaded {
        id: Uuid,
        tic: u64,
        files: Vec<RecordedFile>,
        bytes: u64,
        missing: Vec<u16>,
    },
    Searching {
        id: Uuid,
        tic: u64,
        attempt: u32,
    },
    Analysed {
        id: Uuid,
        tic: u64,
        wall_seconds: f64,
        signals: usize,
        report: String,
        experimental: bool,
    },
    Sent {
        id: Uuid,
        tic: u64,
        status: ReceiptKind,
    },
    GaveBack {
        id: Uuid,
        tic: u64,
        reason: ReleaseReason,
        why: GiveBackCause,
    },
    Dropped {
        id: Uuid,
        tic: Option<u64>,
        why: DropCause,
    },
    Waiting {
        why: WaitReason,
        seconds: u64,
    },
    ComputeOff {
        ending: bool,
    },
    ComputeBack,
    Stopping {
        after_current: bool,
    },
    Note {
        text: String,
    },
}

impl Record {
    /// `event`, seen at `at`.
    pub fn new(at: OffsetDateTime, event: &Event) -> Self {
        Self {
            at,
            event: Recorded::of(event),
        }
    }

    /// The event again. `bytes` gives the light curve with a SHA-256, when
    /// the caller has it; a file it does not have comes back empty (its
    /// size in `bytes` stays the recorded one).
    pub fn event(&self, bytes: &dyn Fn(&str) -> Option<Arc<[u8]>>) -> Event {
        self.event.event(bytes)
    }

    /// One line of a `.jsonl` file, without the line end.
    pub fn to_line(&self) -> String {
        serde_json::to_string(self).expect("a record is plain data")
    }

    /// Reads a `.jsonl` file's text: one record per line, empty lines
    /// skipped. Fails on the first line that is not a record.
    pub fn parse_lines(text: &str) -> anyhow::Result<Vec<Record>> {
        text.lines()
            .enumerate()
            .filter(|(_, line)| !line.trim().is_empty())
            .map(|(n, line)| {
                serde_json::from_str(line)
                    .map_err(|e| anyhow::anyhow!("line {} is not an event record: {e}", n + 1))
            })
            .collect()
    }
}

impl Recorded {
    /// `event` without its light-curve bytes.
    pub fn of(event: &Event) -> Self {
        match event.clone() {
            Event::Recovered {
                held,
                waiting,
                lost_claim,
            } => Recorded::Recovered {
                held,
                waiting,
                lost_claim,
            },
            Event::Claimed { id, tic, task } => Recorded::Claimed {
                id,
                tic,
                engine: task.engine,
                campaign: task.campaign,
                sectors: task.sectors,
                deadline: task.deadline,
                experimental: task.experimental,
                role: task.role,
            },
            Event::NoStar { retry_in, ending } => Recorded::NoStar {
                retry_in_ms: u64::try_from(retry_in.as_millis()).unwrap_or(u64::MAX),
                ending,
            },
            Event::Downloading { id, tic, sectors } => Recorded::Downloading { id, tic, sectors },
            Event::Downloaded {
                id,
                tic,
                files,
                bytes,
                missing,
            } => Recorded::Downloaded {
                id,
                tic,
                files: files
                    .iter()
                    .map(|(sector, data)| RecordedFile {
                        sector: *sector,
                        sha256: sha256_hex(data),
                        bytes: data.len() as u64,
                    })
                    .collect(),
                bytes,
                missing,
            },
            Event::Searching { id, tic, attempt } => Recorded::Searching { id, tic, attempt },
            Event::Analysed {
                id,
                tic,
                wall_seconds,
                signals,
                report,
                experimental,
            } => Recorded::Analysed {
                id,
                tic,
                wall_seconds,
                signals,
                report: report.to_string(),
                experimental,
            },
            Event::Sent { id, tic, status } => Recorded::Sent { id, tic, status },
            Event::GaveBack {
                id,
                tic,
                reason,
                why,
            } => Recorded::GaveBack {
                id,
                tic,
                reason,
                why,
            },
            Event::Dropped { id, tic, why } => Recorded::Dropped { id, tic, why },
            Event::Waiting { why, seconds } => Recorded::Waiting { why, seconds },
            Event::ComputeOff { ending } => Recorded::ComputeOff { ending },
            Event::ComputeBack => Recorded::ComputeBack,
            Event::Stopping { after_current } => Recorded::Stopping { after_current },
            Event::Note(text) => Recorded::Note { text },
        }
    }

    /// See [`Record::event`].
    pub fn event(&self, bytes: &dyn Fn(&str) -> Option<Arc<[u8]>>) -> Event {
        match self.clone() {
            Recorded::Recovered {
                held,
                waiting,
                lost_claim,
            } => Event::Recovered {
                held,
                waiting,
                lost_claim,
            },
            Recorded::Claimed {
                id,
                tic,
                engine,
                campaign,
                sectors,
                deadline,
                experimental,
                role,
            } => Event::Claimed {
                id,
                tic,
                task: TaskBrief {
                    engine,
                    campaign,
                    sectors,
                    deadline,
                    experimental,
                    role,
                },
            },
            Recorded::NoStar {
                retry_in_ms,
                ending,
            } => Event::NoStar {
                retry_in: Duration::from_millis(retry_in_ms),
                ending,
            },
            Recorded::Downloading { id, tic, sectors } => Event::Downloading { id, tic, sectors },
            Recorded::Downloaded {
                id,
                tic,
                files,
                bytes: total,
                missing,
            } => Event::Downloaded {
                id,
                tic,
                files: files
                    .iter()
                    .map(|file| {
                        let data = bytes(&file.sha256).unwrap_or_else(|| Arc::from(Vec::new()));
                        (file.sector, data)
                    })
                    .collect(),
                bytes: total,
                missing,
            },
            Recorded::Searching { id, tic, attempt } => Event::Searching { id, tic, attempt },
            Recorded::Analysed {
                id,
                tic,
                wall_seconds,
                signals,
                report,
                experimental,
            } => Event::Analysed {
                id,
                tic,
                wall_seconds,
                signals,
                report: Arc::from(report),
                experimental,
            },
            Recorded::Sent { id, tic, status } => Event::Sent { id, tic, status },
            Recorded::GaveBack {
                id,
                tic,
                reason,
                why,
            } => Event::GaveBack {
                id,
                tic,
                reason,
                why,
            },
            Recorded::Dropped { id, tic, why } => Event::Dropped { id, tic, why },
            Recorded::Waiting { why, seconds } => Event::Waiting { why, seconds },
            Recorded::ComputeOff { ending } => Event::ComputeOff { ending },
            Recorded::ComputeBack => Event::ComputeBack,
            Recorded::Stopping { after_current } => Event::Stopping { after_current },
            Recorded::Note { text } => Event::Note(text),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id() -> Uuid {
        Uuid::parse_str("5a1e0000-0000-4000-8000-000000000001").unwrap()
    }

    /// One event of every kind (and every cause), with sample values.
    fn every_event(curve: &Arc<[u8]>) -> Vec<Event> {
        let mut events = vec![
            Event::Recovered {
                held: 1,
                waiting: 2,
                lost_claim: true,
            },
            Event::Claimed {
                id: id(),
                tic: 261136679,
                task: TaskBrief {
                    engine: transit_core::ALGORITHM.into(),
                    campaign: "known-planets-test-1".into(),
                    sectors: vec![1, 2],
                    deadline: OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap(),
                    experimental: true,
                    role: Role::Copy,
                },
            },
            Event::NoStar {
                retry_in: Duration::from_millis(900_500),
                ending: false,
            },
            Event::Downloading {
                id: id(),
                tic: 261136679,
                sectors: vec![1, 2],
            },
            Event::Downloaded {
                id: id(),
                tic: 261136679,
                files: vec![(1, Arc::clone(curve))],
                bytes: curve.len() as u64,
                missing: vec![2],
            },
            Event::Searching {
                id: id(),
                tic: 261136679,
                attempt: 2,
            },
            Event::Analysed {
                id: id(),
                tic: 261136679,
                wall_seconds: 3.125,
                signals: 2,
                report: Arc::from(r#"{"tic":261136679}"#),
                experimental: true,
            },
            Event::Sent {
                id: id(),
                tic: 261136679,
                status: ReceiptKind::Duplicate,
            },
            Event::ComputeOff { ending: true },
            Event::ComputeBack,
            Event::Stopping {
                after_current: true,
            },
            Event::Note("a line".into()),
        ];
        for why in [
            GiveBackCause::SavedTaskRefused("x".into()),
            GiveBackCause::NotKept,
            GiveBackCause::RefusedTask("y".into()),
            GiveBackCause::Unfinished { times: 2 },
            GiveBackCause::EngineFailed("z".into()),
            GiveBackCause::AnalysisFailed { times: 3 },
            GiveBackCause::NoLightCurve,
            GiveBackCause::Deadline("d".into()),
            GiveBackCause::BadFile("b".into()),
        ] {
            events.push(Event::GaveBack {
                id: id(),
                tic: 1,
                reason: ReleaseReason::BadFile,
                why,
            });
        }
        for (tic, why) in [
            (None, DropCause::Unreadable("u".into())),
            (Some(1), DropCause::FailsChecks("c".into())),
            (Some(1), DropCause::Gone),
            (Some(1), DropCause::Conflict),
            (Some(1), DropCause::TooLarge),
            (Some(1), DropCause::Refused("r".into())),
            (Some(1), DropCause::NotKnown { times: 3 }),
        ] {
            events.push(Event::Dropped { id: id(), tic, why });
        }
        for why in [
            WaitReason::Network,
            WaitReason::Server(503),
            WaitReason::RateLimited,
            WaitReason::Unknown,
        ] {
            events.push(Event::Waiting { why, seconds: 60 });
        }
        events
    }

    #[test]
    fn every_event_comes_back_through_a_line() {
        let curve: Arc<[u8]> = Arc::from(b"SIMPLE  =    T".to_vec());
        let digest = sha256_hex(&curve);
        let lookup = |sha: &str| (sha == digest).then(|| Arc::clone(&curve));
        let at = OffsetDateTime::from_unix_timestamp(1_765_000_000).unwrap();
        let events = every_event(&curve);
        let text: String = events
            .iter()
            .map(|e| Record::new(at, e).to_line() + "\n")
            .collect();
        let back = Record::parse_lines(&text).unwrap();
        assert_eq!(back.len(), events.len());
        for (record, event) in back.iter().zip(&events) {
            assert_eq!(record.at, at);
            assert_eq!(&record.event(&lookup), event);
        }
    }

    #[test]
    fn downloaded_keeps_digests_not_bytes() {
        let curve: Arc<[u8]> = Arc::from(vec![7u8; 100]);
        let event = Event::Downloaded {
            id: id(),
            tic: 5,
            files: vec![(3, Arc::clone(&curve))],
            bytes: 100,
            missing: Vec::new(),
        };
        let line = Record::new(OffsetDateTime::UNIX_EPOCH, &event).to_line();
        assert!(line.contains(&sha256_hex(&curve)), "{line}");
        assert!(line.contains(r#""bytes":100"#), "{line}");
        // Without the bytes the file comes back empty, its size kept.
        let back = Record::parse_lines(&line).unwrap()[0].event(&|_| None);
        let Event::Downloaded { files, bytes, .. } = back else {
            panic!("{back:?}");
        };
        assert_eq!(
            (files.len(), files[0].0, files[0].1.len(), bytes),
            (1, 3, 0, 100)
        );
    }

    #[test]
    fn a_bad_line_is_named() {
        let error = Record::parse_lines("\n{\"at\":1}\n").unwrap_err();
        assert!(error.to_string().starts_with("line 2 "), "{error}");
    }
}

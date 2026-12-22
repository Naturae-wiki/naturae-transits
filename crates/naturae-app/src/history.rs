//! What this app saw of each star, kept in `history.jsonl` in the app's
//! own folder (beside the work folder, never inside it: plan, D9). My
//! stars and Signals are drawn from it.
//!
//! One record per assignment. The file is written a line at a time: a line
//! holds what one event of the loop told (`Analysed`, `Sent`, `GaveBack`,
//! `Dropped`), or the curve of a star once it was read, and a later line
//! of the same assignment adds to the earlier ones. Reading the file puts
//! them together again; a line that cannot be read is skipped.
//!
//! Bounds: the last [`MAX_RECORDS`] stars, and the curves of the last
//! [`MAX_PREVIEWS`] of them. The file is rewritten, one line per star,
//! when the app starts and whenever [`COMPACT_AFTER`] bytes were added to
//! it since.
//!
//! Nothing here is sent anywhere, and nothing here reaches a report: the
//! records are made from the events, after the loop did its work.

use std::io::Write;
use std::path::{Component, Path, PathBuf};

use naturae_client::events::{DropCause, Event, GiveBackCause, ReceiptKind};
use naturae_client::searches;
use serde::{Deserialize, Serialize};
use time::{Date, OffsetDateTime, UtcOffset};
use transit_core::{Flag, Report};
use transit_protocol::{MAX_STANDINGS, Standing, StandingState};
use uuid::Uuid;

use crate::preview::{SectorCurve, StarCurves};
use crate::star_icon::Look;

pub const FILE: &str = "history.jsonl";
/// The most stars kept.
pub const MAX_RECORDS: usize = 10_000;
/// The most stars whose curve is kept (the newest).
pub const MAX_PREVIEWS: usize = 200;
/// The file is rewritten after this many bytes were added to it.
const COMPACT_AFTER: u64 = 2 << 20;
/// A history file larger than this is not read (the bounds keep it far
/// below).
const MAX_BYTES: u64 = 64 << 20;
/// Stars in hand remembered at once (their campaign and sectors, until
/// their report is finished).
const MAX_PENDING: usize = 64;
/// Days after a star with signals was sent during which its agreed result
/// is asked about again, until a verifier checked it.
pub const CHECK_DAYS: i64 = 7;

/// What became of an assignment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// The report is finished and waits to be sent.
    Analysed,
    /// The site took the report.
    Sent,
    /// The site had this very report from this computer already.
    AlreadySent,
    /// The star was given back to the site.
    GivenBack(GiveBackCause),
    /// The finished report was dropped.
    Dropped(DropCause),
}

impl Outcome {
    /// Whether the site took the report.
    pub fn is_sent(&self) -> bool {
        matches!(self, Outcome::Sent | Outcome::AlreadySent)
    }
}

/// A repeating signal, or one dip seen once.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Periodic,
    SingleDip,
}

/// One signal of a report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Signal {
    pub kind: Kind,
    pub sector: u16,
    /// `None` for a single dip.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_days: Option<f64>,
    /// Relative depth (0.00025 = 0.025 %).
    pub depth: f64,
    pub snr: f64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub flags: Vec<Flag>,
    /// The middle of the (first) dip, BTJD: where the chart marks it.
    pub t0_btjd: f64,
    /// Dips seen, for a repeating signal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub n_transits: Option<u32>,
    /// A single dip that falls on the repeating signal of its sector.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub on_pattern: bool,
}

/// The curve of one sector, as the chart draws it (the app's own cleaned
/// and binned curve: display only).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectorPreview {
    pub sector: u16,
    pub n_points: usize,
    pub span_days: f64,
    /// Time of the first measurement, BTJD: "day 0" of the chart.
    pub t0: f64,
    /// (day, change in parts per million), as [`crate::preview::Preview`].
    pub bins: Vec<(f32, f32)>,
}

/// One assignment, as far as this app saw it. Also the form of a line of
/// the file, where only what the line tells is there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Record {
    pub id: Uuid,
    pub tic: u64,
    /// The search the star was for (`naturae_client::searches`, by its
    /// id). `None`: a record from before there could be more than one, so
    /// the search of TESS.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub search: Option<String>,
    /// The campaign's name, as the site sent it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub campaign: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sectors: Vec<u16>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub claimed_at: Option<OffsetDateTime>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub analysed_at: Option<OffsetDateTime>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub sent_at: Option<OffsetDateTime>,
    /// When the star was given back or its report dropped.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub ended_at: Option<OffsetDateTime>,
    /// How long the search took on this computer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub wall_seconds: Option<f64>,
    /// The size of the files downloaded for this star, and when: the day
    /// they count for in the daily download limit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bytes: Option<u64>,
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "time::serde::rfc3339::option"
    )]
    pub downloaded_at: Option<OffsetDateTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub experimental: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub outcome: Option<Outcome>,
    /// The signals of the report; `None` when no report was finished, or
    /// when it could not be read here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub signals: Option<Vec<Signal>>,
    /// The curves, for the newest stars.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preview: Option<Vec<SectorPreview>>,
    /// How bright the star is and its temperature, from its file; `None`
    /// for a star searched before the app kept it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<Look>,
    /// What became of the sent report among the others' results, as the
    /// site last told; `None` until it did.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub standing: Option<Standing>,
}

impl Record {
    fn new(id: Uuid, tic: u64) -> Self {
        Self {
            id,
            tic,
            search: None,
            campaign: None,
            sectors: Vec::new(),
            claimed_at: None,
            analysed_at: None,
            sent_at: None,
            ended_at: None,
            wall_seconds: None,
            bytes: None,
            downloaded_at: None,
            experimental: None,
            outcome: None,
            signals: None,
            preview: None,
            look: None,
            standing: None,
        }
    }

    /// Adds what a later line tells.
    fn merge(&mut self, later: Record) {
        fn put<T>(old: &mut Option<T>, new: Option<T>) {
            if new.is_some() {
                *old = new;
            }
        }
        put(&mut self.search, later.search);
        put(&mut self.campaign, later.campaign);
        if !later.sectors.is_empty() {
            self.sectors = later.sectors;
        }
        put(&mut self.claimed_at, later.claimed_at);
        put(&mut self.analysed_at, later.analysed_at);
        put(&mut self.sent_at, later.sent_at);
        put(&mut self.ended_at, later.ended_at);
        put(&mut self.wall_seconds, later.wall_seconds);
        put(&mut self.bytes, later.bytes);
        put(&mut self.downloaded_at, later.downloaded_at);
        put(&mut self.experimental, later.experimental);
        put(&mut self.outcome, later.outcome);
        put(&mut self.signals, later.signals);
        put(&mut self.preview, later.preview);
        put(&mut self.look, later.look);
        put(&mut self.standing, later.standing);
    }

    /// When the star was done with: sent, given back, dropped, or, until
    /// then, searched.
    pub fn finished_at(&self) -> Option<OffsetDateTime> {
        self.sent_at.or(self.ended_at).or(self.analysed_at)
    }

    /// Whether the site took this star's report.
    pub fn is_sent(&self) -> bool {
        self.outcome.as_ref().is_some_and(Outcome::is_sent)
    }

    /// The repeating signals of the report.
    pub fn periodic(&self) -> impl Iterator<Item = &Signal> {
        self.signals
            .iter()
            .flatten()
            .filter(|s| s.kind == Kind::Periodic)
    }

    /// The single dips of the report that are on no repeating signal.
    pub fn lone_dips(&self) -> impl Iterator<Item = &Signal> {
        self.signals
            .iter()
            .flatten()
            .filter(|s| s.kind == Kind::SingleDip && !s.on_pattern)
    }
}

/// The signals of a report, repeating ones first, as the report has them.
pub fn signals_of(report: &Report) -> Vec<Signal> {
    let periodic = report.periodic.iter().map(|s| Signal {
        kind: Kind::Periodic,
        sector: s.sector,
        period_days: Some(s.period_days),
        depth: s.depth,
        snr: s.snr,
        flags: s.flags.clone(),
        t0_btjd: s.t0_btjd,
        n_transits: Some(s.n_transits),
        on_pattern: false,
    });
    let dips = report.dips.iter().map(|d| Signal {
        kind: Kind::SingleDip,
        sector: d.sector,
        period_days: None,
        depth: d.depth,
        snr: d.snr,
        flags: Vec::new(),
        t0_btjd: d.t0_btjd,
        n_transits: None,
        on_pattern: d.matches_periodic,
    });
    periodic.chain(dips).collect()
}

/// The curves of a star in the form the file keeps: the bins of each
/// sector that could be drawn, rounded to what a screen can show.
pub fn preview_of(curves: &StarCurves) -> Vec<SectorPreview> {
    curves
        .sectors
        .iter()
        .filter_map(|(_, curve)| match curve {
            SectorCurve::Ready(p) => Some(SectorPreview {
                sector: p.sector,
                n_points: p.n_points,
                span_days: p.span_days,
                t0: p.t0,
                bins: p
                    .bins
                    .iter()
                    .map(|&(day, ppm)| ((day * 1000.0).round() / 1000.0, ppm.round()))
                    .collect(),
            }),
            _ => None,
        })
        .collect()
}

/// A star in hand: what its claim told, until its report is finished.
#[derive(Debug, Clone)]
struct Pending {
    id: Uuid,
    search: Option<String>,
    campaign: Option<String>,
    sectors: Vec<u16>,
    claimed_at: Option<OffsetDateTime>,
    bytes: Option<u64>,
    downloaded_at: Option<OffsetDateTime>,
    preview: Option<Vec<SectorPreview>>,
    look: Option<Look>,
}

/// The history of this computer.
#[derive(Debug)]
pub struct History {
    /// Where the file is; `None` keeps the history in memory only (a
    /// picture, a test, or an app folder that cannot be used).
    path: Option<PathBuf>,
    file: Option<std::fs::File>,
    /// Oldest first.
    records: Vec<Record>,
    pending: Vec<Pending>,
    /// Bytes added to the file since it was last rewritten.
    added: u64,
    max_records: usize,
    max_previews: usize,
    /// Why the file could not be read or written, when it could not.
    failure: Option<String>,
}

impl Default for History {
    fn default() -> Self {
        Self::memory()
    }
}

impl History {
    /// A history kept in memory only.
    pub fn memory() -> Self {
        Self::with_bounds(MAX_RECORDS, MAX_PREVIEWS)
    }

    /// The same, with other bounds (tests).
    pub fn with_bounds(max_records: usize, max_previews: usize) -> Self {
        Self {
            path: None,
            file: None,
            records: Vec::new(),
            pending: Vec::new(),
            added: 0,
            max_records,
            max_previews,
            failure: None,
        }
    }

    /// A history in memory holding `records`, oldest first (a picture).
    pub fn of(records: Vec<Record>) -> Self {
        let mut history = Self::memory();
        history.records = records;
        history.records.retain(|r| r.outcome.is_some());
        history.trim();
        history
    }

    /// The records, oldest first, as [`History::of`] takes them.
    pub fn into_records(self) -> Vec<Record> {
        self.records
    }

    /// The history kept in `app_dir`, read and tidied. `state_dir` is the
    /// work loop's folder: a folder that is it, or inside it, is refused,
    /// and nothing is written.
    pub fn open(app_dir: &Path, state_dir: &Path) -> std::io::Result<Self> {
        Self::open_with_bounds(app_dir, state_dir, MAX_RECORDS, MAX_PREVIEWS)
    }

    pub fn open_with_bounds(
        app_dir: &Path,
        state_dir: &Path,
        max_records: usize,
        max_previews: usize,
    ) -> std::io::Result<Self> {
        if inside(app_dir, state_dir) {
            return Err(std::io::Error::other(
                "the history is never kept inside the work folder",
            ));
        }
        let mut history = Self::with_bounds(max_records, max_previews);
        let path = app_dir.join(FILE);
        let mut lines = 0usize;
        // Looked at without following a link; read as a regular file only,
        // so a link or a FIFO in its place fails at once.
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.file_type().is_file() && meta.len() > MAX_BYTES => {
                // Not ours to guess at: left as it is, and said.
                return Err(std::io::Error::other(format!(
                    "{} is larger than a history can be",
                    path.display()
                )));
            }
            Ok(_) => {
                // Bytes, so one bad line cannot make the whole file
                // unreadable.
                let bytes = naturae_client::fetch::read_regular_file(&path, MAX_BYTES)
                    .map_err(|e| std::io::Error::other(format!("{e:#}")))?;
                for line in bytes.split(|b| *b == b'\n') {
                    if line.iter().all(u8::is_ascii_whitespace) {
                        continue;
                    }
                    lines += 1;
                    if let Ok(record) = serde_json::from_slice::<Record>(line) {
                        history.take(record);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e),
        }
        // A line that told nothing of what became of the star (a curve
        // whose star was never recorded) is no record.
        history.records.retain(|r| r.outcome.is_some());
        history.trim();
        history.path = Some(path);
        if lines != history.records.len() {
            history.compact()?;
        }
        Ok(history)
    }

    /// Why the file could not be written, if it could not.
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    /// Says that the history is kept in memory only, and why.
    pub fn failed(mut self, why: String) -> Self {
        self.failure = Some(why);
        self
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    /// The stars, newest first.
    pub fn records(&self) -> impl Iterator<Item = &Record> {
        self.records.iter().rev()
    }

    pub fn get(&self, id: Uuid) -> Option<&Record> {
        self.records.iter().rev().find(|r| r.id == id)
    }

    /// Every signal of the reports the site took, newest star first.
    pub fn sent_signals(&self) -> impl Iterator<Item = (&Record, &Signal)> {
        self.records()
            .filter(|r| r.is_sent())
            .flat_map(|r| r.signals.iter().flatten().map(move |s| (r, s)))
    }

    /// The bytes downloaded on the local day `date`: the stars in the
    /// records and those still in hand. A star downloaded just before the
    /// app was closed, and not finished, is not counted.
    pub fn downloaded_on(&self, date: Date, offset: UtcOffset) -> u64 {
        let on =
            |at: Option<OffsetDateTime>| at.is_some_and(|at| at.to_offset(offset).date() == date);
        let done = self
            .records
            .iter()
            .filter(|r| on(r.downloaded_at))
            .filter_map(|r| r.bytes);
        let in_hand = self
            .pending
            .iter()
            .filter(|p| on(p.downloaded_at))
            .filter_map(|p| p.bytes);
        done.chain(in_hand).sum()
    }

    /// The reports the site took on the local day `date`.
    pub fn sent_on(&self, date: Date, offset: UtcOffset) -> u64 {
        self.records
            .iter()
            .filter(|r| r.is_sent())
            .filter(|r| {
                r.sent_at
                    .is_some_and(|at| at.to_offset(offset).date() == date)
            })
            .count() as u64
    }

    /// One event of the loop, seen at `at`.
    pub fn note(&mut self, event: &Event, at: OffsetDateTime) {
        match event {
            Event::Claimed { id, task, .. } => {
                let star = self.pending(*id);
                star.search = searches::of_family(&task.engine).map(|s| s.id.to_string());
                star.campaign = Some(task.campaign.clone());
                star.sectors = task.sectors.clone();
                star.claimed_at = Some(at);
            }
            Event::Downloading { id, sectors, .. } => {
                let star = self.pending(*id);
                if star.sectors.is_empty() {
                    star.sectors = sectors.clone();
                }
            }
            Event::Downloaded { id, bytes, .. } => {
                let star = self.pending(*id);
                star.bytes = Some(*bytes);
                star.downloaded_at = Some(at);
            }
            Event::Analysed {
                id,
                tic,
                wall_seconds,
                report,
                experimental,
                ..
            } => {
                let report: Option<Report> = crate::searches::tess_report(report);
                let mut line = self.claimed(*id, *tic);
                if line.sectors.is_empty() {
                    line.sectors = report
                        .iter()
                        .flat_map(|r| r.sectors.iter().map(|s| s.sector))
                        .collect();
                }
                line.analysed_at = Some(at);
                line.wall_seconds = Some(*wall_seconds);
                line.experimental = Some(*experimental);
                line.outcome = Some(Outcome::Analysed);
                line.signals = report.as_ref().map(signals_of);
                // The record holds them from here on: the star in hand
                // gives up its curve, and its download is counted once.
                if let Some(p) = self.pending.iter_mut().find(|p| p.id == *id) {
                    p.bytes = None;
                    p.downloaded_at = None;
                    line.preview = p.preview.take();
                    line.look = p.look.take();
                }
                self.add(line);
            }
            Event::Sent { id, tic, status } => {
                let mut line = Record::new(*id, *tic);
                line.sent_at = Some(at);
                line.outcome = Some(match status {
                    ReceiptKind::Accepted => Outcome::Sent,
                    ReceiptKind::Duplicate => Outcome::AlreadySent,
                });
                self.pending.retain(|p| p.id != *id);
                self.add(line);
            }
            Event::GaveBack { id, tic, why, .. } => {
                let mut line = self.claimed(*id, *tic);
                line.ended_at = Some(at);
                line.outcome = Some(Outcome::GivenBack(why.clone()));
                self.pending.retain(|p| p.id != *id);
                self.add(line);
            }
            Event::Dropped { id, tic, why } => {
                // A result that could not even be read names no star; it
                // is recorded only for a star already known here.
                let Some(tic) = tic.or_else(|| self.get(*id).map(|r| r.tic)) else {
                    return;
                };
                let mut line = self.claimed(*id, tic);
                line.ended_at = Some(at);
                line.outcome = Some(Outcome::Dropped(why.clone()));
                self.pending.retain(|p| p.id != *id);
                self.add(line);
            }
            _ => {}
        }
    }

    /// The curves of star `id` were read: kept with its record, or, until
    /// its report is finished, with the star in hand.
    pub fn curves(&mut self, id: Uuid, curves: &StarCurves) {
        let preview = Some(preview_of(curves)).filter(|p| !p.is_empty());
        let look = Some(curves.look).filter(Look::is_known);
        if preview.is_none() && look.is_none() {
            return;
        }
        if let Some(record) = self.get(id) {
            let mut line = Record::new(id, record.tic);
            line.preview = preview;
            line.look = look;
            self.add(line);
        } else {
            let star = self.pending(id);
            star.preview = preview;
            star.look = look;
        }
    }

    /// The brightness and temperature of star `id`, read later.
    pub fn set_look(&mut self, id: Uuid, look: Look) {
        let Some(record) = self.get(id) else {
            return;
        };
        let mut line = Record::new(id, record.tic);
        line.look = Some(look);
        self.add(line);
    }

    /// The stars with no look yet, newest first: (star, TIC, its first
    /// sector). Those with no sector are left out.
    pub fn missing_looks(&self) -> Vec<(Uuid, u64, u16)> {
        self.records
            .iter()
            .rev()
            .filter(|r| r.look.is_none())
            .filter_map(|r| Some((r.id, r.tic, *r.sectors.first()?)))
            .collect()
    }

    /// What the site told about sent stars: a line for each whose standing
    /// changed. Ids this history does not hold are left alone.
    pub fn set_standings(&mut self, standings: &[Standing]) {
        for standing in standings {
            let Some(record) = self.get(standing.id) else {
                continue;
            };
            if record.standing.as_ref() == Some(standing) {
                continue;
            }
            let mut line = Record::new(standing.id, record.tic);
            line.standing = Some(standing.clone());
            self.add(line);
        }
    }

    /// The sent stars to ask the site about, newest first, at most
    /// [`MAX_STANDINGS`]: those it said nothing of yet, those still waiting
    /// for other results, and, for [`CHECK_DAYS`] after they were sent,
    /// agreed ones with signals no verifier has checked yet.
    pub fn standings_due(&self, now: OffsetDateTime) -> Vec<Uuid> {
        self.records
            .iter()
            .rev()
            .filter(|r| r.is_sent())
            .filter(|r| match &r.standing {
                None => true,
                Some(s) => match s.state {
                    StandingState::Pending => true,
                    StandingState::Agreed => {
                        !s.checked
                            && r.signals.as_ref().is_some_and(|v| !v.is_empty())
                            && r.sent_at
                                .is_some_and(|at| now - at < time::Duration::days(CHECK_DAYS))
                    }
                    StandingState::Outvoted => false,
                },
            })
            .map(|r| r.id)
            .take(MAX_STANDINGS)
            .collect()
    }

    /// A line for star `id` with what its claim told.
    fn claimed(&self, id: Uuid, tic: u64) -> Record {
        let mut line = Record::new(id, tic);
        if let Some(star) = self.pending.iter().find(|p| p.id == id) {
            line.search = star.search.clone();
            line.campaign = star.campaign.clone();
            line.sectors = star.sectors.clone();
            line.claimed_at = star.claimed_at;
            line.bytes = star.bytes;
            line.downloaded_at = star.downloaded_at;
        }
        line
    }

    fn pending(&mut self, id: Uuid) -> &mut Pending {
        if let Some(i) = self.pending.iter().position(|p| p.id == id) {
            return &mut self.pending[i];
        }
        if self.pending.len() >= MAX_PENDING {
            self.pending.remove(0);
        }
        self.pending.push(Pending {
            id,
            search: None,
            campaign: None,
            sectors: Vec::new(),
            claimed_at: None,
            bytes: None,
            downloaded_at: None,
            preview: None,
            look: None,
        });
        self.pending.last_mut().expect("just pushed")
    }

    /// Puts a line into the records (no file).
    fn take(&mut self, line: Record) {
        match self.records.iter().rposition(|r| r.id == line.id) {
            Some(i) => self.records[i].merge(line),
            None => self.records.push(line),
        }
    }

    /// Keeps the bounds: the newest stars, and the curves of the newest
    /// of those.
    fn trim(&mut self) {
        if self.records.len() > self.max_records {
            let extra = self.records.len() - self.max_records;
            self.records.drain(..extra);
        }
        let keep_from = self.records.len().saturating_sub(self.max_previews);
        for record in &mut self.records[..keep_from] {
            record.preview = None;
        }
    }

    /// A line: into the records, and onto the end of the file.
    fn add(&mut self, line: Record) {
        let written = serde_json::to_vec(&line).ok();
        self.take(line);
        self.trim();
        let (Some(mut bytes), Some(path)) = (written, self.path.clone()) else {
            return;
        };
        bytes.push(b'\n');
        let result = (|| -> std::io::Result<()> {
            if self.file.is_none() {
                if let Some(dir) = path.parent() {
                    crate::settings::make_private_dir(dir)?;
                }
                self.file = Some(crate::settings::open_private(&path, true)?);
            }
            let file = self.file.as_mut().expect("just opened");
            file.write_all(&bytes)
        })();
        match result {
            Ok(()) => {
                self.added += bytes.len() as u64;
                if self.added >= COMPACT_AFTER {
                    let _ = self.compact().map_err(|e| self.fail(&path, &e));
                }
            }
            Err(e) => self.fail(&path, &e),
        }
    }

    /// The file could not be written: said once, and kept to show.
    fn fail(&mut self, path: &Path, error: &std::io::Error) {
        self.file = None;
        if self.failure.is_none() {
            eprintln!("the history could not be written: {error}");
        }
        self.failure = Some(format!("{}: {error}", path.display()));
    }

    /// Rewrites the file, one line per star: whole, never half written.
    fn compact(&mut self) -> std::io::Result<()> {
        let Some(path) = self.path.clone() else {
            return Ok(());
        };
        self.file = None;
        let dir = path.parent().unwrap_or(Path::new("."));
        crate::settings::make_private_dir(dir)?;
        let mut bytes = Vec::new();
        for record in &self.records {
            serde_json::to_writer(&mut bytes, record).map_err(std::io::Error::other)?;
            bytes.push(b'\n');
        }
        crate::settings::write_private(dir, FILE, &bytes)?;
        self.added = 0;
        Ok(())
    }
}

/// Whether `dir` is `state` or a folder inside it, by their names (made
/// absolute, with `.` and `..` worked out) and, where the folders exist,
/// by where they really are.
pub fn inside(dir: &Path, state: &Path) -> bool {
    fn plain(path: &Path) -> PathBuf {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
        let mut out = PathBuf::new();
        for part in path.components() {
            match part {
                Component::CurDir => {}
                Component::ParentDir => {
                    out.pop();
                }
                other => out.push(other),
            }
        }
        out
    }
    /// The real place of the longest part of `path` that exists, with the
    /// rest of the name after it.
    fn real(path: &Path) -> PathBuf {
        let mut rest = Vec::new();
        let mut at = path.to_path_buf();
        loop {
            if let Ok(found) = at.canonicalize() {
                return rest.iter().rev().fold(found, |p, name| p.join(name));
            }
            match (at.file_name().map(|n| n.to_os_string()), at.parent()) {
                (Some(name), Some(parent)) => {
                    rest.push(name);
                    at = parent.to_path_buf();
                }
                _ => return path.to_path_buf(),
            }
        }
    }
    let (dir, state) = (plain(dir), plain(state));
    dir.starts_with(&state) || real(&dir).starts_with(real(&state))
}

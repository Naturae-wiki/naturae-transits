//! Screens built from a recorded run, for screenshots and tests: the
//! events of `tests/fixtures/events/three-stars.jsonl` (written by the
//! end-to-end scenario `e2e_library_drives_the_loop`) replayed into a
//! [`Model`], up to the moment a state needs, plus the few events a run of
//! three stars does not have (a pause, computing switched off, an error).
//! No clock, no network: the same state gives the same screen.
//!
//! A recording keeps each light-curve file as its SHA-256, not its bytes.
//! [`known_curve`] finds the bytes again for the files of the recorded run
//! that can be had without storing them: pi Mensae is the engine's own test
//! file, and the quiet stars are made by the same code as the harness's
//! (`quiet_star` in the end-to-end harness), seed for seed. A file it does
//! not know comes back empty, and the screen says it could not be read.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use naturae_client::events::{
    DropCause, Event, GiveBackCause, LoopError, ReceiptKind, TaskBrief, WaitReason,
};
use naturae_client::record::{Record, Recorded};
use naturae_client::work::Summary;
use time::{Duration, OffsetDateTime, UtcOffset};
use transit_protocol::{MeResponse, ReleaseReason, Role, sha256_hex};
use uuid::Uuid;

use crate::app::Screen;
use crate::history::{self, History};
use crate::model::{LinkFailure, Model};
use crate::preview::{self, StarCurves};
use crate::settings::Layout;

/// The recorded run, as the repository holds it, from this crate's folder.
pub const EVENTS: &str = "tests/fixtures/events/three-stars.jsonl";

/// A file of the repository, named from this crate's folder. Cargo names
/// the folder when it runs the program or a test; started by hand, the
/// program is taken to be at the top of the repository. The folder is not
/// compiled in, so a packaged program carries no path of the computer it
/// was built on.
pub fn repo_file(from_crate: &str) -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR")
        .map_or_else(|| "crates/naturae-app".into(), std::path::PathBuf::from)
        .join(from_crate)
}

/// The states a screenshot can show, with what each one is.
pub const STATES: [(&str, &str); 42] = [
    (
        "not-connected",
        "no token on this computer: the first run's welcome",
    ),
    ("connect-asking", "first run: the site is asked for a code"),
    ("connect-code", "first run: the code, with its time left"),
    (
        "connect-no-browser",
        "first run: the code, when the browser could not be opened",
    ),
    (
        "connect-done",
        "first run: connected, before the work starts",
    ),
    (
        "connect-already",
        "first run: the command line had connected this computer",
    ),
    ("connect-expired", "first run: the code expired"),
    (
        "connect-refused",
        "first run: the link was refused on the site",
    ),
    (
        "connect-too-many",
        "first run: the account has too many computers",
    ),
    (
        "connect-not-saved",
        "first run: the token could not be kept (the longest words)",
    ),
    ("disconnected", "the site no longer knows this computer"),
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
        "flags",
        "the last finished star's signal has every flag the engine can give",
    ),
    (
        "sectors",
        "a star of two sectors (two recorded stars put together)",
    ),
    (
        "resumed",
        "the last star was picked up from an earlier run: no curve",
    ),
    (
        "waiting-reopened",
        "the app was opened again, every campaign is done: the last star of the history",
    ),
    (
        "waiting",
        "the site has no star to give; the last one stays",
    ),
    ("paused", "paused by the person"),
    (
        "daily-limit",
        "paused by the app: today's downloads reached the daily limit",
    ),
    (
        "on-battery",
        "paused by the app: the computer is on battery (a rule of when to work)",
    ),
    ("compute-off", "computing is switched off on the site"),
    ("offline", "the site cannot be reached"),
    ("update-needed", "the site needs a newer version"),
    ("error", "something else stopped the work"),
    (
        "not-in-test",
        "the account is not in the closed test: the account page is offered",
    ),
    (
        "blocked",
        "the account is blocked from computing: the account page is offered",
    ),
    ("demo", "as searching, in the demo build"),
    (
        "simple",
        "the simple view: a star in hand, others finished today",
    ),
    ("simple-first", "the simple view: the first star is in hand"),
    ("simple-paused", "the simple view: paused by the person"),
    (
        "my-stars",
        "My stars: the recorded run, and stars given back, dropped and waiting",
    ),
    ("my-stars-empty", "My stars: before any star is finished"),
    (
        "my-star",
        "My stars: a star opened, with its curve and signals",
    ),
    (
        "my-star-sectors",
        "My stars: a star of two sectors opened, its signal with flags",
    ),
    (
        "my-star-numbers",
        "My stars: a star opened whose curve is no longer kept",
    ),
    (
        "signals-screen",
        "Signals: every signal of the reports sent",
    ),
    ("signals-screen-empty", "Signals: before any signal"),
    (
        "this-computer",
        "This computer: the settings, the account, the folders, the versions",
    ),
];

/// The computer's name in the first-run states.
const COMPUTER: &str = "Kitchen computer";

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
        Self::load(&repo_file(EVENTS))
    }

    /// The events, with the light-curve bytes that [`known_curve`] finds.
    pub fn events(&self) -> Vec<(OffsetDateTime, Event)> {
        events_of(&self.records)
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

fn events_of(records: &[Record]) -> Vec<(OffsetDateTime, Event)> {
    records
        .iter()
        .map(|r| (r.at, r.event(&known_curve)))
        .collect()
}

/// The bytes of a light curve of the recorded run, by SHA-256: the files
/// that can be made again or are in the repository already. Made once.
pub fn known_curve(sha256: &str) -> Option<Arc<[u8]>> {
    static KNOWN: OnceLock<HashMap<String, Arc<[u8]>>> = OnceLock::new();
    let known = KNOWN.get_or_init(|| {
        let mut files: Vec<Vec<u8>> = Vec::new();
        if let Ok(bytes) = std::fs::read(repo_file(PI_MEN)) {
            files.push(bytes);
        }
        // `quiet(n)` of the end-to-end scenarios: TIC 990000000 + n, sector
        // n % 20 + 3, seed 1000 + n; the recorded run used 31 and 32.
        for n in [31u64, 32] {
            files.push(quiet_star(990_000_000 + n, (n % 20) as u16 + 3, 1000 + n));
        }
        files
            .into_iter()
            .map(|bytes| (sha256_hex(&bytes), Arc::from(bytes)))
            .collect()
    });
    known.get(sha256).cloned()
}

/// pi Mensae in sector 1, the engine's own test file.
const PI_MEN: &str = "../transit-core/tests/fixtures/pimen_s0001_lc.fits";

/// A star with nothing to find, byte for byte as the end-to-end harness
/// writes it: 27 days of 2-minute points of flat flux with Gaussian noise
/// (the engine's `synth::flat_curve`), as a minimal FITS light curve.
pub fn quiet_star(tic: u64, sector: u16, seed: u64) -> Vec<u8> {
    fn card(text: &str) -> Vec<u8> {
        let mut card = text.as_bytes().to_vec();
        card.resize(80, b' ');
        card
    }
    fn pad(mut bytes: Vec<u8>, fill: u8) -> Vec<u8> {
        while !bytes.len().is_multiple_of(2880) {
            bytes.push(fill);
        }
        bytes
    }
    fn header(cards: &[String]) -> Vec<u8> {
        let mut out: Vec<u8> = cards.iter().flat_map(|c| card(c)).collect();
        out.extend(card("END"));
        pad(out, b' ')
    }
    let curve = transit_core::synth::flat_curve(1500.0, 27.0, 2.0, 5e-4, seed);
    let rows = curve.time.len();
    let mut data = Vec::with_capacity(rows * 20);
    for i in 0..rows {
        data.extend_from_slice(&curve.time[i].to_be_bytes());
        data.extend_from_slice(&((curve.flux[i] * 10_000.0) as f32).to_be_bytes());
        data.extend_from_slice(&((curve.flux_err[i] * 10_000.0) as f32).to_be_bytes());
        data.extend_from_slice(&0i32.to_be_bytes());
    }
    let mut bytes = header(&[
        "SIMPLE  =                    T".into(),
        "BITPIX  =                    8".into(),
        "NAXIS   =                    0".into(),
        "EXTEND  =                    T".into(),
        format!("TICID   = {tic:>20}"),
        format!("SECTOR  = {sector:>20}"),
    ]);
    let columns = [
        ("TIME", "D"),
        ("PDCSAP_FLUX", "E"),
        ("PDCSAP_FLUX_ERR", "E"),
        ("QUALITY", "J"),
    ];
    let mut cards = vec![
        "XTENSION= 'BINTABLE'".to_string(),
        "BITPIX  =                    8".into(),
        "NAXIS   =                    2".into(),
        format!("NAXIS1  = {:>20}", 20),
        format!("NAXIS2  = {rows:>20}"),
        "PCOUNT  =                    0".into(),
        "GCOUNT  =                    1".into(),
        format!("TFIELDS = {:>20}", columns.len()),
    ];
    for (i, (name, form)) in columns.iter().enumerate() {
        cards.push(format!("{:<8}= '{name}'", format!("TTYPE{}", i + 1)));
        cards.push(format!("{:<8}= '1{form}'", format!("TFORM{}", i + 1)));
    }
    bytes.extend(header(&cards));
    bytes.extend(pad(data, 0));
    bytes
}

/// The curves of `files`, read once per set of files (the same recorded
/// files are replayed by many states).
fn curves_of(files: &[(u16, Arc<[u8]>)]) -> Arc<StarCurves> {
    type Read = HashMap<Vec<(u16, String)>, Arc<StarCurves>>;
    static READ: OnceLock<Mutex<Read>> = OnceLock::new();
    let key: Vec<(u16, String)> = files.iter().map(|(s, b)| (*s, sha256_hex(b))).collect();
    let read = READ.get_or_init(Default::default);
    if let Some(curves) = read.lock().unwrap_or_else(|e| e.into_inner()).get(&key) {
        return Arc::clone(curves);
    }
    let curves = Arc::new(preview::star_curves(files));
    read.lock()
        .unwrap_or_else(|e| e.into_inner())
        .insert(key, Arc::clone(&curves));
    curves
}

/// Replays `events` into `model`, as the window does: the curves of each
/// download are read when it arrives (here at once, on this thread).
pub fn replay(model: &mut Model, events: &[(OffsetDateTime, Event)]) {
    for (at, event) in events {
        model.apply(event, *at);
        if let Event::Downloaded { id, files, .. } = event {
            model.curves_ready(*id, curves_of(files));
        }
    }
}

/// The records of one star (the `star`-th claim), without its claim and
/// download: as the loop reports a star it picks up from an earlier run.
fn resumed(records: &[Record], star: usize) -> Vec<Record> {
    let id = records.iter().filter_map(|r| match &r.event {
        Recorded::Claimed { id, .. } => Some(*id),
        _ => None,
    });
    let Some(id) = id.into_iter().nth(star) else {
        return Vec::new();
    };
    records
        .iter()
        .filter(|r| match &r.event {
            Recorded::Searching { id: i, .. }
            | Recorded::Analysed { id: i, .. }
            | Recorded::Sent { id: i, .. } => *i == id,
            Recorded::Recovered { .. } => true,
            _ => false,
        })
        .cloned()
        .collect()
}

/// One star of two sectors, put together from the first two stars of the
/// recording: the first star's TIC and claim, both stars' files, and one
/// report holding both reports' sectors and signals. The engine searches
/// each sector on its own, so each sector's part is the engine's own.
fn two_sectors(records: &[Record]) -> Result<Vec<Record>, String> {
    let as_value = |r: &Record| serde_json::to_value(r).map_err(|e| e.to_string());
    let of_kind = |kind: &str, star: usize| -> Result<serde_json::Value, String> {
        let i = after(records, kind, Some(star), 0);
        let r = records.get(i.wrapping_sub(1)).ok_or(format!("no {kind}"))?;
        as_value(r)
    };
    let mut claimed = of_kind("claimed", 0)?;
    let mut downloading = of_kind("downloading", 0)?;
    let mut downloaded = of_kind("downloaded", 0)?;
    let searching = of_kind("searching", 0)?;
    let mut analysed = of_kind("analysed", 0)?;
    let sent = of_kind("sent", 0)?;
    let other_download = of_kind("downloaded", 1)?;
    let other_analysed = of_kind("analysed", 1)?;

    let other_sectors = other_download["event"]["files"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    let mut sectors: Vec<u64> = Vec::new();
    for file in downloaded["event"]["files"]
        .as_array()
        .into_iter()
        .flatten()
        .chain(&other_sectors)
    {
        sectors.extend(file["sector"].as_u64());
    }
    claimed["event"]["sectors"] = sectors.clone().into();
    downloading["event"]["sectors"] = sectors.into();
    let files = downloaded["event"]["files"]
        .as_array_mut()
        .ok_or("no files")?;
    files.extend(other_sectors);
    let both = downloaded["event"]["bytes"].as_u64().unwrap_or(0)
        + other_download["event"]["bytes"].as_u64().unwrap_or(0);
    downloaded["event"]["bytes"] = both.into();

    let parse = |v: &serde_json::Value| -> Result<serde_json::Value, String> {
        serde_json::from_str(v["event"]["report"].as_str().ok_or("no report")?)
            .map_err(|e| e.to_string())
    };
    let mut report = parse(&analysed)?;
    let other = parse(&other_analysed)?;
    for key in ["sectors", "periodic", "dips", "variables"] {
        let more = other[key].as_array().cloned().unwrap_or_default();
        report[key]
            .as_array_mut()
            .ok_or(format!("no {key}"))?
            .extend(more);
    }
    let signals = report["periodic"].as_array().map_or(0, Vec::len)
        + report["dips"].as_array().map_or(0, Vec::len);
    analysed["event"]["report"] = report.to_string().into();
    analysed["event"]["signals"] = signals.into();
    let wall = analysed["event"]["wall_seconds"].as_f64().unwrap_or(0.0)
        + other_analysed["event"]["wall_seconds"]
            .as_f64()
            .unwrap_or(0.0);
    analysed["event"]["wall_seconds"] = wall.into();

    let mut out = vec![records[0].clone()];
    for v in [claimed, downloading, downloaded, searching, analysed, sent] {
        out.push(serde_json::from_value(v).map_err(|e| e.to_string())?);
    }
    Ok(out)
}

/// Everything a picture of a computing screen is drawn from.
pub struct Scene {
    pub model: Model,
    pub screen: Screen,
    /// The history behind My stars and Signals, oldest first.
    pub records: Vec<history::Record>,
    /// The star opened on My stars.
    pub open: Option<Uuid>,
    /// The layout of the Now screen.
    pub layout: Layout,
}

/// The TIC of the star of two sectors in the history of the pictures.
const TWO_SECTORS_TIC: u64 = 990_000_041;

/// A record with another assignment id and star, `seconds` later.
fn retold(record: &Record, id: Uuid, tic: u64, seconds: i64) -> Result<Record, String> {
    let mut value = serde_json::to_value(record).map_err(|e| e.to_string())?;
    if value["event"].get("id").is_some() {
        value["event"]["id"] = id.to_string().into();
        value["event"]["tic"] = tic.into();
    }
    let mut record: Record = serde_json::from_value(value).map_err(|e| e.to_string())?;
    record.at += Duration::seconds(seconds);
    Ok(record)
}

/// Every flag the engine can put on a repeating signal, as reports
/// write them.
const ALL_FLAGS: [&str; 7] = [
    "OddEvenMismatch",
    "SecondaryEclipse",
    "VShaped",
    "TooDeep",
    "NearGaps",
    "FewTransits",
    "PhaseLocked",
];

/// The records with `flags` put on every repeating signal of their
/// reports: what the engine would say of a signal that looks like two
/// stars eclipsing each other. The recorded run has no flagged signal.
fn flagged(records: &[Record], flags: &[&str]) -> Result<Vec<Record>, String> {
    records
        .iter()
        .map(|record| {
            let mut value = serde_json::to_value(record).map_err(|e| e.to_string())?;
            if let Some(text) = value["event"]["report"].as_str() {
                let mut report: serde_json::Value =
                    serde_json::from_str(text).map_err(|e| e.to_string())?;
                for signal in report["periodic"].as_array_mut().into_iter().flatten() {
                    signal["flags"] = flags.to_vec().into();
                }
                value["event"]["report"] = report.to_string().into();
            }
            serde_json::from_value(value).map_err(|e| e.to_string())
        })
        .collect()
}

/// The history of the pictures: the three stars of the recorded run, as
/// the app would have written them, then stars the run does not have,
/// one for each thing that can become of a star. `previews` is how many
/// curves are kept.
fn history_of(recording: &Recording, previews: usize) -> Result<(History, Vec<Uuid>), String> {
    let records = &recording.records;
    let mut history = History::with_bounds(history::MAX_RECORDS, previews);
    let feed = |history: &mut History, events: &[(OffsetDateTime, Event)]| {
        for (at, event) in events {
            history.note(event, *at);
            if let Event::Downloaded { id, files, .. } = event {
                history.curves(*id, &curves_of(files));
            }
        }
    };
    let whole = recording.events();
    feed(&mut history, &whole[..whole.len() - 1]);
    let end = records.last().map(|r| r.at).ok_or("an empty recording")?;
    let id = Uuid::from_u128;

    // A star of two sectors, its signal flagged.
    let two = flagged(&two_sectors(records)?, &["OddEvenMismatch", "VShaped"])?
        .iter()
        .map(|r| retold(r, id(41), TWO_SECTORS_TIC, 60))
        .collect::<Result<Vec<_>, _>>()?;
    feed(&mut history, &events_of(&two));

    // A star with nothing to find, searched again and again below.
    let quiet = after(records, "analysed", Some(1), 0);
    let Some(Recorded::Analysed {
        report,
        wall_seconds,
        ..
    }) = records.get(quiet.wrapping_sub(1)).map(|r| &r.event)
    else {
        return Err("no report of the second star".into());
    };
    let claim = |n: u128, tic: u64, sector: u16| Event::Claimed {
        id: id(n),
        tic,
        task: TaskBrief {
            engine: transit_core::ALGORITHM.into(),
            campaign: "e2e-library".into(),
            sectors: vec![sector],
            deadline: end + Duration::days(2),
            experimental: true,
            role: Role::Copy,
        },
    };
    let analysed = |n: u128, tic: u64| Event::Analysed {
        id: id(n),
        tic,
        wall_seconds: *wall_seconds,
        signals: 0,
        report: Arc::from(report.as_str()),
        experimental: true,
    };
    let at = |seconds: i64| end + Duration::seconds(seconds);
    let more = [
        // No light curve: given back.
        (at(120), claim(52, 990_000_052, 7)),
        (
            at(121),
            Event::GaveBack {
                id: id(52),
                tic: 990_000_052,
                reason: ReleaseReason::BadFile,
                why: GiveBackCause::NoLightCurve,
            },
        ),
        // Searched, and then the site no longer needed it.
        (at(180), claim(53, 990_000_053, 8)),
        (at(183), analysed(53, 990_000_053)),
        (
            at(184),
            Event::Dropped {
                id: id(53),
                tic: Some(990_000_053),
                why: DropCause::Gone,
            },
        ),
        // The site had this very report already.
        (at(240), claim(63, 990_000_063, 9)),
        (at(243), analysed(63, 990_000_063)),
        (
            at(244),
            Event::Sent {
                id: id(63),
                tic: 990_000_063,
                status: ReceiptKind::Duplicate,
            },
        ),
        // Searched, not sent yet.
        (at(300), claim(64, 990_000_064, 10)),
        (at(303), analysed(64, 990_000_064)),
    ];
    feed(&mut history, &more);

    let first = records
        .iter()
        .find_map(|r| match &r.event {
            Recorded::Claimed { id, .. } => Some(*id),
            _ => None,
        })
        .ok_or("no claim")?;
    // What the site told of some: confirmed, still waiting, another kept.
    let standing = |id, state, others, checked| transit_protocol::Standing {
        id,
        state,
        others,
        checked,
    };
    use transit_protocol::StandingState::{Agreed, Outvoted, Pending};
    history.set_standings(&[
        standing(first, Agreed, 1, true),
        standing(id(41), Pending, 0, false),
        standing(id(63), Agreed, 2, false),
        standing(id(62), Outvoted, 0, false),
    ]);
    Ok((history, vec![first, id(41)]))
}

/// The account's computers on This computer: this one, holding a star, and
/// an older one last seen two days ago.
fn devices_of(model: &Model) -> Vec<transit_protocol::AccountDevice> {
    use transit_protocol::{AccountDevice, Scope};
    let label = model
        .me
        .as_ref()
        .map_or_else(|| COMPUTER.to_string(), |me| me.device.label.clone());
    vec![
        AccountDevice {
            id: Uuid::from_u128(1),
            label,
            scope: Scope::Volunteer,
            platform: "macos-aarch64".into(),
            client: "naturae-desktop 0.1.0".into(),
            linked_at: model.now - Duration::days(3),
            last_used_at: model.now,
            this: true,
            stars_sent: 200,
            holding: 1,
        },
        AccountDevice {
            id: Uuid::from_u128(2),
            label: "Old laptop".into(),
            scope: Scope::Volunteer,
            platform: "linux-x86_64".into(),
            client: "naturae-transits 0.1.0".into(),
            linked_at: model.now - Duration::days(12),
            last_used_at: model.now - Duration::days(2),
            this: false,
            stars_sent: 12,
            holding: 0,
        },
        AccountDevice {
            id: Uuid::from_u128(3),
            label: "Pixel 8".into(),
            scope: Scope::Volunteer,
            platform: "android-aarch64".into(),
            client: "naturae-mobile 0.1.0".into(),
            linked_at: model.now - Duration::days(1),
            last_used_at: model.now - Duration::minutes(8),
            this: false,
            stars_sent: 31,
            holding: 0,
        },
    ]
}

/// The state of [`model`] a picture of My stars or Signals sits on.
fn base_of(state: &str) -> &str {
    match state {
        "my-stars" | "my-star" | "my-star-sectors" | "my-star-numbers" | "signals-screen"
        | "this-computer" => "no-signal",
        "simple" => "searching",
        "simple-first" => "first-star",
        "simple-paused" => "paused",
        "my-stars-empty" | "signals-screen-empty" => "first-star",
        other => other,
    }
}

/// The scene of a named state (see [`STATES`]): its model, and for the
/// states of My stars and Signals the screen and the history.
pub fn scene(state: &str, recording: &Recording) -> Result<Scene, String> {
    let mut model = model(state, recording)?;
    if state == "this-computer" {
        model.devices = Some(devices_of(&model));
    }
    let (screen, previews, open) = match state {
        "my-stars" => (Screen::Stars, history::MAX_PREVIEWS, None),
        "my-star" => (Screen::Stars, history::MAX_PREVIEWS, Some(0)),
        "my-star-sectors" => (Screen::Stars, history::MAX_PREVIEWS, Some(1)),
        "my-star-numbers" => (Screen::Stars, 0, Some(0)),
        "signals-screen" => (Screen::Signals, history::MAX_PREVIEWS, None),
        "my-stars-empty" => (Screen::Stars, 0, None),
        "signals-screen-empty" => (Screen::Signals, 0, None),
        "this-computer" => (Screen::Computer, 0, None),
        "waiting-reopened" => (Screen::Now, history::MAX_PREVIEWS, None),
        _ => (Screen::Now, 0, None),
    };
    let (records, open) = if (base_of(state) == "no-signal" && state != "no-signal")
        || matches!(state, "simple" | "simple-paused" | "waiting-reopened")
    {
        let (history, stars) = history_of(recording, previews)?;
        (history.into_records(), open.map(|n: usize| stars[n]))
    } else {
        (Vec::new(), None)
    };
    Ok(Scene {
        model,
        screen,
        records,
        open,
        layout: if state.starts_with("simple") {
            Layout::Simple
        } else {
            Layout::Observatory
        },
    })
}

/// The model of a named state (see [`STATES`]).
pub fn model(state: &str, recording: &Recording) -> Result<Model, String> {
    let state = base_of(state);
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
    if state != "not-connected" && !state.starts_with("connect-") {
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
        "not-connected" => {
            model.not_connected();
            model.set_name(COMPUTER);
        }
        _ if state.starts_with("connect-") => {
            model.not_connected();
            model.set_name(COMPUTER);
            let code = |model: &mut Model| {
                model.code_arrived(
                    "WDJB-MJHT".into(),
                    "https://naturae.wiki/link".into(),
                    "https://naturae.wiki/link?code=WDJB-MJHT".into(),
                    std::time::Duration::from_secs(600),
                    start,
                );
                // Eighteen seconds later.
                model.tick(start + Duration::seconds(18));
            };
            match state {
                "connect-asking" => model.code_asked(),
                "connect-code" => code(&mut model),
                "connect-no-browser" => {
                    code(&mut model);
                    model.browser_failed();
                }
                "connect-done" => model.connected(Some(COMPUTER.into())),
                "connect-already" => model.connected(None),
                "connect-expired" => model.link_failed(LinkFailure::Expired),
                "connect-refused" => model.link_failed(LinkFailure::Refused),
                "connect-too-many" => model.link_failed(LinkFailure::TooManyDevices),
                "connect-not-saved" => model.link_failed(LinkFailure::NotSaved),
                other => return Err(format!("no state named {other}")),
            }
        }
        "disconnected" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
            model.loop_ended(&Err(Arc::new(LoopError::Disconnected)));
        }
        "sectors" | "resumed" => {
            let records = if state == "sectors" {
                two_sectors(records)?
            } else {
                resumed(records, 0)
            };
            let events = events_of(&records);
            replay(&mut model, &events);
            let last = events.last().map(|(at, _)| *at).unwrap_or(start);
            later(&mut model, last);
        }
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
        "flags" => {
            let records = flagged(records, &ALL_FLAGS)?;
            let events = events_of(&records);
            let upto = after(&records, "sent", Some(0), 0);
            replay(&mut model, &events[..upto]);
            later(&mut model, events[upto - 1].0);
        }
        "no-signal" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
        }
        "waiting-reopened" => {
            // A new run: nothing finished in it, the history holds the rest.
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
        "daily-limit" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
            model.limit_asked(crate::settings::DEFAULT_DAILY_CAP_MB);
            model.loop_ended(&Ok(Summary::default()));
        }
        "on-battery" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
            model.rule_asked(crate::rules::PauseReason::OnBattery);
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
        "update-needed" | "error" | "not-in-test" | "blocked" => {
            replay(&mut model, whole);
            model.me_arrived(me());
            later(&mut model, end);
            let error = if state == "not-in-test" {
                LoopError::NotInTest
            } else if state == "blocked" {
                LoopError::Blocked
            } else if state == "error" {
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

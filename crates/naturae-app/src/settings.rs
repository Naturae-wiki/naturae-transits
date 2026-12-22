//! The app's own settings, `settings.json` in the app's folder (beside the
//! work folder, never inside it: plan, D9): the group of screens the
//! window was last on, and the choices of "This computer" (how many stars
//! at a time, the network limits, the palette, the rules of when to work).
//! Fields this version does not know are kept as they are, so a later
//! version's file survives an older one; a missing or broken file is the
//! defaults, and a value that makes no sense is replaced by its default
//! and said (see [`load_noted`]).

use std::path::Path;

use serde_json::{Map, Value};

use crate::wiki::Group;

const FILE: &str = "settings.json";
const VERSION: u64 = 1;
/// A settings file larger than this is not read.
const MAX_BYTES: u64 = 1 << 20;

/// How much larger "Larger text" draws everything.
pub const LARGER_TEXT_SCALE: f32 = 1.25;
/// Stars searched at once by default (D13): one.
pub const DEFAULT_JOBS: usize = 1;
/// The most stars at a time on any computer: what the site lets one
/// computer hold (its `LIVE_PER_DEVICE`).
pub const MOST_JOBS: usize = 4;
/// The download rate cap, megabits per second (the command line's default).
pub const DEFAULT_MAX_MBPS: f64 = 20.0;
/// The most megabytes downloaded in a day (D18).
pub const DEFAULT_DAILY_CAP_MB: u64 = 500;

/// Rates the file may hold, megabits per second.
const MBPS: std::ops::RangeInclusive<f64> = 0.1..=10_000.0;
/// Daily caps the file may hold, megabytes.
const DAILY_MB: std::ops::RangeInclusive<u64> = 1..=1_000_000;
/// Minutes without a key or the mouse the file may hold.
const IDLE_MINUTES: std::ops::RangeInclusive<u64> = 1..=24 * 60;

/// The most stars at a time on a computer of `cores` cores: half of them,
/// at least one, at most [`MOST_JOBS`] (D13).
pub fn max_jobs(cores: usize) -> usize {
    naturae_client::work::max_jobs(cores).min(MOST_JOBS)
}

/// The palette: the system's, or one chosen.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Night,
    Day,
}

impl Appearance {
    pub const ALL: [Appearance; 3] = [Appearance::System, Appearance::Night, Appearance::Day];

    fn key(self) -> &'static str {
        match self {
            Appearance::System => "system",
            Appearance::Night => "night",
            Appearance::Day => "day",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.key() == key)
    }
}

/// The layout of the main screen (D8): every number, or plain sentences.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Layout {
    #[default]
    Observatory,
    Simple,
}

impl Layout {
    pub const ALL: [Layout; 2] = [Layout::Observatory, Layout::Simple];

    fn key(self) -> &'static str {
        match self {
            Layout::Observatory => "observatory",
            Layout::Simple => "simple",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|l| l.key() == key)
    }
}

/// When to work (D17); followed by `rules`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rules {
    pub pause_on_battery: bool,
    /// Pause when the system reports that it is warm (macOS).
    pub pause_when_warm: bool,
    /// Work only after this many minutes without a key or the mouse.
    pub only_when_idle_minutes: Option<u32>,
    /// Work only between these two times of the day, in minutes after
    /// midnight (the second may be the earlier: over midnight).
    pub only_between: Option<(u16, u16)>,
}

impl Default for Rules {
    fn default() -> Self {
        Self {
            pause_on_battery: true,
            pause_when_warm: true,
            only_when_idle_minutes: None,
            only_between: None,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// Reading or computing: what the window was last on. `None` before
    /// the person has chosen once.
    pub last_group: Option<Group>,
    /// Stars at a time, as chosen; see [`Settings::jobs_on`].
    pub jobs: usize,
    /// The download rate cap, megabits per second; `None` for none.
    pub max_mbps: Option<f64>,
    /// The most megabytes downloaded in a day; `None` for no limit.
    pub daily_cap_mb: Option<u64>,
    pub appearance: Appearance,
    /// Everything in the windows a quarter larger.
    pub larger_text: bool,
    /// The mark does not move, whatever the system says (the system's own
    /// "reduce motion" is followed too).
    pub reduce_motion: bool,
    pub layout: Layout,
    pub rules: Rules,
    /// The person was told once that closing the window leaves the app
    /// working in the menu bar or the tray.
    pub background_told: bool,
    /// Everything else the file held.
    rest: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            last_group: None,
            jobs: DEFAULT_JOBS,
            max_mbps: Some(DEFAULT_MAX_MBPS),
            daily_cap_mb: Some(DEFAULT_DAILY_CAP_MB),
            appearance: Appearance::default(),
            larger_text: false,
            reduce_motion: false,
            layout: Layout::default(),
            rules: Rules::default(),
            background_told: false,
            rest: Map::new(),
        }
    }
}

impl Settings {
    /// These settings, with `group` as the one last used.
    pub fn on(mut self, group: Group) -> Self {
        self.last_group = Some(group);
        self
    }

    /// Stars at a time on a computer of `cores` cores: what was chosen,
    /// never more than [`max_jobs`] (the file may come from a larger
    /// computer).
    pub fn jobs_on(&self, cores: usize) -> usize {
        self.jobs.clamp(1, max_jobs(cores))
    }

    /// The daily cap in bytes.
    pub fn daily_cap_bytes(&self) -> Option<u64> {
        self.daily_cap_mb.map(|mb| mb.saturating_mul(1_000_000))
    }
}

/// "22:30" for 1350 minutes after midnight.
pub fn clock(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

fn minutes(clock: &str) -> Option<u16> {
    let (h, m) = clock.split_once(':')?;
    let digits = |s: &str| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit());
    if !digits(h) || !digits(m) {
        return None;
    }
    let (h, m): (u16, u16) = (h.parse().ok()?, m.parse().ok()?);
    (h < 24 && m < 60).then_some(h * 60 + m)
}

/// Reads the field `key` of `map` with `read`. A field that is not there
/// is `None`; one that `read` refuses is `None` too, and noted.
fn field<T>(
    map: &Map<String, Value>,
    key: &str,
    notes: &mut Vec<String>,
    read: impl Fn(&Value) -> Option<T>,
) -> Option<T> {
    let value = map.get(key)?;
    let read = read(value);
    if read.is_none() {
        notes.push(format!(
            "settings: \"{key}\" cannot be {value}; the default is used"
        ));
    }
    read
}

/// `null` for none, or what `read` makes of the value.
fn or_none<T>(read: impl Fn(&Value) -> Option<T>) -> impl Fn(&Value) -> Option<Option<T>> {
    move |value| match value {
        Value::Null => Some(None),
        other => read(other).map(Some),
    }
}

fn rules_of(value: &Value, notes: &mut Vec<String>) -> Rules {
    let mut rules = Rules::default();
    let Some(map) = value.as_object() else {
        notes.push("settings: \"rules\" is not a group of rules; the defaults are used".into());
        return rules;
    };
    let mut note = Vec::new();
    if let Some(on) = field(map, "pause_on_battery", &mut note, Value::as_bool) {
        rules.pause_on_battery = on;
    }
    if let Some(on) = field(map, "pause_when_warm", &mut note, Value::as_bool) {
        rules.pause_when_warm = on;
    }
    let idle = or_none(|v| {
        v.as_u64()
            .filter(|n| IDLE_MINUTES.contains(n))
            .map(|n| n as u32)
    });
    if let Some(idle) = field(map, "only_when_idle_minutes", &mut note, idle) {
        rules.only_when_idle_minutes = idle;
    }
    let between = or_none(|v| match v.as_array()?.as_slice() {
        [from, to] => Some((minutes(from.as_str()?)?, minutes(to.as_str()?)?)),
        _ => None,
    });
    if let Some(between) = field(map, "only_between", &mut note, between) {
        rules.only_between = between;
    }
    notes.extend(
        note.into_iter()
            .map(|n| n.replacen("settings:", "settings, rules:", 1)),
    );
    rules
}

/// The settings kept in `dir`, or the defaults.
pub fn load(dir: &Path) -> Settings {
    load_noted(dir).0
}

/// As [`load`], with a line for each value of the file that could not be
/// used and was replaced by its default (for the log).
pub fn load_noted(dir: &Path) -> (Settings, Vec<String>) {
    let path = dir.join(FILE);
    // A regular file of ours, read without following a link and without
    // waiting on a FIFO: anything else is the defaults, at once.
    let map = naturae_client::fetch::read_regular_file(&path, MAX_BYTES)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Map<String, Value>>(&bytes).ok())
        .unwrap_or_default();
    let mut notes = Vec::new();
    let mut settings = Settings {
        last_group: map
            .get("last_group")
            .and_then(Value::as_str)
            .and_then(Group::from_key),
        ..Settings::default()
    };
    let jobs = |v: &Value| {
        v.as_u64()
            .filter(|n| (1..=MOST_JOBS as u64).contains(n))
            .map(|n| n as usize)
    };
    if let Some(jobs) = field(&map, "jobs", &mut notes, jobs) {
        settings.jobs = jobs;
    }
    let mbps = or_none(|v| v.as_f64().filter(|n| MBPS.contains(n)));
    if let Some(mbps) = field(&map, "max_mbps", &mut notes, mbps) {
        settings.max_mbps = mbps;
    }
    let daily = or_none(|v| v.as_u64().filter(|n| DAILY_MB.contains(n)));
    if let Some(daily) = field(&map, "daily_cap_mb", &mut notes, daily) {
        settings.daily_cap_mb = daily;
    }
    let appearance = |v: &Value| v.as_str().and_then(Appearance::from_key);
    if let Some(appearance) = field(&map, "appearance", &mut notes, appearance) {
        settings.appearance = appearance;
    }
    if let Some(on) = field(&map, "larger_text", &mut notes, Value::as_bool) {
        settings.larger_text = on;
    }
    if let Some(on) = field(&map, "reduce_motion", &mut notes, Value::as_bool) {
        settings.reduce_motion = on;
    }
    let layout = |v: &Value| v.as_str().and_then(Layout::from_key);
    if let Some(layout) = field(&map, "layout", &mut notes, layout) {
        settings.layout = layout;
    }
    if let Some(rules) = map.get("rules") {
        settings.rules = rules_of(rules, &mut notes);
    }
    if let Some(told) = field(&map, "background_told", &mut notes, Value::as_bool) {
        settings.background_told = told;
    }
    settings.rest = map;
    (settings, notes)
}

/// Writes `settings` to `dir`, which is made if it is not there, for this
/// user only. The file is replaced whole, never left half written.
pub fn save(dir: &Path, settings: &Settings) -> std::io::Result<()> {
    let mut map = settings.rest.clone();
    map.insert("version".into(), VERSION.into());
    match settings.last_group {
        Some(group) => map.insert("last_group".into(), group.key().into()),
        None => map.remove("last_group"),
    };
    map.insert("jobs".into(), settings.jobs.into());
    map.insert("max_mbps".into(), settings.max_mbps.into());
    map.insert("daily_cap_mb".into(), settings.daily_cap_mb.into());
    map.insert("appearance".into(), settings.appearance.key().into());
    map.insert("larger_text".into(), settings.larger_text.into());
    map.insert("reduce_motion".into(), settings.reduce_motion.into());
    map.insert("layout".into(), settings.layout.key().into());
    map.insert("background_told".into(), settings.background_told.into());
    // The rules this version knows, over whatever else the group held.
    let mut rules = match map.remove("rules") {
        Some(Value::Object(rules)) => rules,
        _ => Map::new(),
    };
    let r = &settings.rules;
    rules.insert("pause_on_battery".into(), r.pause_on_battery.into());
    rules.insert("pause_when_warm".into(), r.pause_when_warm.into());
    rules.insert(
        "only_when_idle_minutes".into(),
        r.only_when_idle_minutes.into(),
    );
    rules.insert(
        "only_between".into(),
        match r.only_between {
            Some((from, to)) => vec![clock(from), clock(to)].into(),
            None => Value::Null,
        },
    );
    map.insert("rules".into(), rules.into());
    let text = serde_json::to_vec_pretty(&Value::Object(map)).map_err(std::io::Error::other)?;
    let mut text = text;
    text.push(b'\n');
    make_private_dir(dir)?;
    write_private(dir, FILE, &text)
}

/// Makes `dir` for this user only if it is not there, and refuses one that
/// is there as a link, as another user's, or open to others to write to
/// (the check the work folder gets).
pub(crate) fn make_private_dir(dir: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(dir).is_err() {
        let mut builder = std::fs::DirBuilder::new();
        builder.recursive(true);
        #[cfg(unix)]
        std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
        builder.create(dir)?;
    }
    naturae_client::work::check_private_dir(dir)
        .map_err(|e| std::io::Error::other(format!("{e:#}")))
}

/// Writes `dir/name` whole, for this user only: through a new file of a
/// random name, never through a link, then renamed into place.
pub(crate) fn write_private(dir: &Path, name: &str, bytes: &[u8]) -> std::io::Result<()> {
    naturae_client::work::write_atomic(dir, name, bytes)
        .map_err(|e| std::io::Error::other(format!("{e:#}")))
}

/// Opens `path` to add to or to lock: for this user only, a regular file,
/// never through a link, never waiting on a FIFO.
pub(crate) fn open_private(path: &Path, append: bool) -> std::io::Result<std::fs::File> {
    naturae_client::work::open_private(path, append)
        .map_err(|e| std::io::Error::other(format!("{e:#}")))
}

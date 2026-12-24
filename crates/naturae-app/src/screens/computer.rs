//! "This computer": how much of the computer the work may use, the
//! network limits, the palette, the account, the folders and the versions
//! (plan, Task 9), the rules of when to work (Task 10) and the start at
//! login (Task 14).

use std::path::{Path, PathBuf};

use iced::widget::{button, column, container, row, space, text};
use iced::{Alignment, Background, Fill};

use crate::app::{App, Disconnect, Message, RuleChange};
use crate::brand::PRODUCT_NAME;
use crate::screens::signals::rule;
use crate::screens::stars::{clear, quiet_button};
use crate::settings::{self, Appearance, Layout};
use crate::style::{MONO, Tokens};
use crate::text as words;
use crate::text::computer as c;
use crate::view::{El, card, eyebrow, note, rounded};
use crate::wiki::view::{scroll, tag};

/// The widest the groups get.
const WIDTH: f32 = 784.0;

/// The download speeds offered, megabits per second.
pub const RATES: [f64; 4] = [5.0, 10.0, 20.0, 50.0];
/// The daily limits offered, megabytes.
pub const DAILY: [u64; 5] = [100, 250, 500, 1000, 2000];

/// The minutes without a key or the mouse offered.
pub const IDLE: [u32; 4] = [2, 5, 10, 30];
/// The hours first offered when "Only between" is switched on: the night.
pub const NIGHT: (u16, u16) = (22 * 60, 7 * 60);
/// One press of an hour's arrows, in minutes.
const HOUR_STEP: u16 = 30;

/// The cores a picture of this screen says the computer has.
pub const PICTURE_CORES: usize = 8;

/// The size of a folder, as far as it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    /// Being measured, off the window's thread.
    Measuring,
    /// The folder is not there (nothing was kept yet).
    Missing,
    Bytes(u64),
}

/// A folder this program keeps things in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub label: &'static str,
    pub path: PathBuf,
    pub size: Size,
}

/// The most files counted in one folder: a folder that is not ours to
/// walk for long (its size is then at least what is shown).
const MAX_FILES: usize = 100_000;

fn size_of(dir: &Path) -> Size {
    if !dir.is_dir() {
        return Size::Missing;
    }
    let (mut bytes, mut seen) = (0u64, 0usize);
    let mut left = vec![dir.to_path_buf()];
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            seen += 1;
            if seen > MAX_FILES {
                return Size::Bytes(bytes);
            }
            // Links are not followed: only what is in the folder itself.
            match entry.file_type() {
                Ok(kind) if kind.is_dir() => left.push(entry.path()),
                Ok(kind) if kind.is_file() => {
                    bytes += entry.metadata().map_or(0, |m| m.len());
                }
                _ => {}
            }
        }
    }
    Size::Bytes(bytes)
}

/// The three folders, not measured yet.
pub fn folders(state_dir: &Path, app_dir: Option<&Path>) -> Vec<Folder> {
    let folder = |label, path: PathBuf| Folder {
        label,
        path,
        size: Size::Measuring,
    };
    let mut all = vec![
        folder(c::WORK_FOLDER, state_dir.to_path_buf()),
        folder(c::CACHE_FOLDER, state_dir.join("cache")),
    ];
    all.extend(app_dir.map(|dir| folder(c::APP_FOLDER, dir.to_path_buf())));
    all
}

/// The same, measured (slow on a large folder: not on the window's thread).
pub fn measured(mut folders: Vec<Folder>) -> Vec<Folder> {
    for folder in &mut folders {
        folder.size = size_of(&folder.path);
    }
    folders
}

/// The folders of a picture: no computer's own.
pub fn picture_folders() -> Vec<Folder> {
    let data = Path::new("~/Library/Application Support/naturae-transits");
    let sizes = [3_412_000, 2_039_040, 1_254_000];
    let mut all = folders(&data.join("work"), Some(&data.join("app")));
    for (folder, bytes) in all.iter_mut().zip(sizes) {
        folder.size = Size::Bytes(bytes);
    }
    all
}

/// A path as it is said: the home folder is `~`.
pub fn shown_path(path: &Path) -> String {
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE"));
    match home.and_then(|home| path.strip_prefix(home).ok().map(Path::to_path_buf)) {
        Some(rest) => Path::new("~").join(rest).display().to_string(),
        None => path.display().to_string(),
    }
}

/// The choices of a row, with the one in use among them even when it is
/// not one of those offered (a value written in the file by hand).
fn with_current<T: PartialOrd + Copy>(offered: &[T], current: Option<T>) -> Vec<T> {
    let mut all = offered.to_vec();
    if let Some(current) = current
        && !all.contains(&current)
    {
        let at = all.iter().position(|v| *v > current).unwrap_or(all.len());
        all.insert(at, current);
    }
    all
}

fn label<'a>(words: &'a str, t: &'static Tokens) -> El<'a> {
    text(words).size(14.5).color(t.strong).into()
}

/// A name and, on the right, its choices.
fn choice<'a>(name: &'a str, choices: Vec<El<'a>>, t: &'static Tokens) -> El<'a> {
    row![
        label(name, t),
        space().width(Fill),
        row(choices).spacing(6).align_y(Alignment::Center)
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

fn group<'a>(name: &str, rows: Vec<El<'a>>, t: &'static Tokens) -> El<'a> {
    let mut inside = column![];
    for (i, item) in rows.into_iter().enumerate() {
        if i > 0 {
            inside = inside.push(rule(t));
        }
        inside = inside.push(container(item).padding([13, 0]).width(Fill));
    }
    column![
        eyebrow(name, t.faint),
        space().height(8),
        card(t, inside).padding([4, 18]).width(Fill),
        space().height(22),
    ]
    .into()
}

fn work<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let most = settings::max_jobs(app.cores);
    let jobs = app.settings().jobs_on(app.cores);
    let chips = (1..=most)
        .map(|n| quiet_button(n.to_string(), n == jobs, Message::SetJobs(n), t))
        .collect();
    let mut notes = column![note(c::jobs_note(app.cores, most), t)].spacing(2);
    if most > 1 {
        notes = notes.push(note(c::JOBS_RESTART, t));
    }
    let stars = column![choice(c::JOBS, chips, t), notes].spacing(8);
    let status = &app.model.status;
    let mut state = row![
        column![
            label(words::pill(status), t),
            note(words::status_line(&app.model), t)
        ]
        .spacing(3)
        .width(Fill)
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    // Pause and Resume only: what else a state asks for is on Now.
    if let Some(action @ ("Pause" | "Resume")) = words::action(status) {
        state = state.push(quiet_button(action.into(), false, Message::TogglePause, t));
    }
    group(c::WORK, vec![stars.into(), state.into(), login(app, t)], t)
}

/// A chip that cannot be pressed.
fn still<'a>(words: &'a str, on: bool, t: &'static Tokens) -> El<'a> {
    container(text(words).size(12.5).color(t.faint))
        .padding([4, 12])
        .style(move |_| container::Style {
            background: on.then(|| Background::from(t.pill)),
            border: iced::Border {
                color: t.border,
                width: 1.0,
                radius: 999.0.into(),
            },
            ..container::Style::default()
        })
        .into()
}

/// Start at login: what the system says now, and the two chips. A build
/// that must not install itself (the demo) shows them still, and says why.
fn login<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let on = app.starts_at_login();
    let login = app.login();
    let refused = login.note();
    // An entry that is there can always be taken away; it is written only
    // for a program that is where it will stay.
    let chips = vec![
        if login.may_turn_on() {
            quiet_button(c::ON.into(), on, Message::LoginItem(true), t)
        } else {
            still(c::ON, on, t)
        },
        if login.can_change() {
            quiet_button(c::OFF.into(), !on, Message::LoginItem(false), t)
        } else {
            still(c::OFF, !on, t)
        },
    ];
    let mut notes = column![note(c::LOGIN_ABOUT, t)].spacing(2);
    if let Some(other) = app.login_names_other() {
        notes = notes.push(note(c::login_names_other(other), t));
    }
    let said = refused.or(app.login_failure().map(c::login_failed));
    if let Some(said) = said {
        notes = notes.push(note(said, t));
    }
    column![choice(c::LOGIN, chips, t), notes].spacing(8).into()
}

/// "On" and "Off", the one in use marked.
fn on_off<'a>(on: bool, change: fn(bool) -> RuleChange, t: &'static Tokens) -> Vec<El<'a>> {
    vec![
        quiet_button(c::ON.into(), on, Message::SetRule(change(true)), t),
        quiet_button(c::OFF.into(), !on, Message::SetRule(change(false)), t),
    ]
}

/// An hour with its two arrows: half an hour earlier, half an hour later.
fn hour<'a>(
    name: &'a str,
    minutes: u16,
    with: impl Fn(u16) -> (u16, u16),
    t: &'static Tokens,
) -> El<'a> {
    let day = 24 * 60;
    let set = |to: u16| Message::SetRule(RuleChange::Between(Some(with(to % day))));
    row![
        note(name, t),
        quiet_button("\u{2212}".into(), false, set(minutes + day - HOUR_STEP), t),
        text(settings::clock(minutes))
            .size(13.5)
            .font(MONO)
            .color(t.strong),
        quiet_button("+".into(), false, set(minutes + HOUR_STEP), t),
    ]
    .spacing(6)
    .align_y(Alignment::Center)
    .into()
}

/// The searches this computer takes part in. With one there is nothing to
/// choose, so it is said and not offered.
fn searches<'a>(t: &'static Tokens) -> El<'a> {
    let rows = crate::searches::all()
        .map(|about| {
            row![
                column![label(about.name, t), note(about.what, t)]
                    .spacing(3)
                    .width(Fill),
                tag(c::SEARCH_ON.into(), t),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
        })
        .collect();
    group(c::SEARCHES, rows, t)
}

fn when<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let rules = app.settings().rules;
    let machine = app.machine();
    let battery = column![
        choice(
            c::BATTERY,
            on_off(rules.pause_on_battery, RuleChange::Battery, t),
            t
        ),
        note(c::battery_now(machine.on_battery), t)
    ]
    .spacing(8);
    let warm = column![
        choice(
            c::WARM,
            on_off(rules.pause_when_warm, RuleChange::Warm, t),
            t
        ),
        note(c::warm_now(machine.thermal), t)
    ]
    .spacing(8);
    let idle_now = rules.only_when_idle_minutes;
    let mut idle_chips: Vec<El<'a>> = vec![quiet_button(
        c::OFF.into(),
        idle_now.is_none(),
        Message::SetRule(RuleChange::Idle(None)),
        t,
    )];
    idle_chips.extend(with_current(&IDLE, idle_now).into_iter().map(|m| {
        quiet_button(
            c::idle_choice(m),
            idle_now == Some(m),
            Message::SetRule(RuleChange::Idle(Some(m))),
            t,
        )
    }));
    let idle = column![
        choice(c::IDLE, idle_chips, t),
        note(c::idle_now(machine.idle_seconds), t)
    ]
    .spacing(8);
    let between = rules.only_between;
    let mut hours_chips: Vec<El<'a>> = Vec::new();
    if let Some((from, to)) = between {
        hours_chips.push(hour(c::HOURS_FROM, from, move |from| (from, to), t));
        hours_chips.push(hour(c::HOURS_TO, to, move |to| (from, to), t));
    }
    hours_chips.push(quiet_button(
        c::ON.into(),
        between.is_some(),
        Message::SetRule(RuleChange::Between(Some(between.unwrap_or(NIGHT)))),
        t,
    ));
    hours_chips.push(quiet_button(
        c::OFF.into(),
        between.is_none(),
        Message::SetRule(RuleChange::Between(None)),
        t,
    ));
    let hours = column![choice(c::HOURS, hours_chips, t), note(c::HOURS_NOTE, t)].spacing(8);
    group(
        c::WHEN,
        vec![
            battery.into(),
            warm.into(),
            idle.into(),
            hours.into(),
            note(c::WHEN_NOTE, t),
        ],
        t,
    )
}

fn network<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let settings = app.settings();
    let rate = settings.max_mbps;
    let mut rates: Vec<El<'a>> = with_current(&RATES, rate)
        .into_iter()
        .map(|mbps| quiet_button(c::rate(mbps), rate == Some(mbps), Message::SetRate(mbps), t))
        .collect();
    if rate.is_none() {
        // Only a file written by hand has no cap: said, not offered.
        rates.push(note(c::NO_CAP, t));
    }
    let cap = settings.daily_cap_mb;
    let mut daily: Vec<El<'a>> = with_current(&DAILY, cap)
        .into_iter()
        .map(|mb| {
            quiet_button(
                words::megabytes(mb * 1_000_000),
                cap == Some(mb),
                Message::SetDailyCap(Some(mb)),
                t,
            )
        })
        .collect();
    daily.push(quiet_button(
        c::NO_CAP.into(),
        cap.is_none(),
        Message::SetDailyCap(None),
        t,
    ));
    let used = c::downloaded_today(app.downloaded_today(), settings.daily_cap_bytes());
    group(
        c::NETWORK,
        vec![
            column![choice(c::RATE, rates, t), note(c::RATE_NOTE, t)]
                .spacing(8)
                .into(),
            column![choice(c::DAILY, daily, t), note(used, t)]
                .spacing(8)
                .into(),
        ],
        t,
    )
}

fn appearance<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let now = app.settings().appearance;
    let chips = Appearance::ALL
        .into_iter()
        .map(|a| {
            quiet_button(
                c::appearance(a).into(),
                a == now,
                Message::SetAppearance(a),
                t,
            )
        })
        .collect();
    let settings = app.settings();
    let layouts = Layout::ALL
        .into_iter()
        .map(|l| {
            quiet_button(
                c::layout(l).into(),
                l == settings.layout,
                Message::SetLayout(l),
                t,
            )
        })
        .collect();
    let layout = column![
        choice(c::LAYOUT, layouts, t),
        note(c::layout_note(settings.layout), t)
    ]
    .spacing(8);
    let switch = |on: bool, message: fn(bool) -> Message| {
        vec![
            quiet_button(c::ON.into(), on, message(true), t),
            quiet_button(c::OFF.into(), !on, message(false), t),
        ]
    };
    let larger = column![
        choice(
            c::LARGER_TEXT,
            switch(settings.larger_text, Message::SetLargerText),
            t
        ),
        note(c::LARGER_TEXT_NOTE, t)
    ]
    .spacing(8);
    let motion = column![
        choice(
            c::REDUCE_MOTION,
            switch(settings.reduce_motion, Message::SetReduceMotion),
            t
        ),
        note(c::reduce_motion_note(app.calm(), settings.reduce_motion), t)
    ]
    .spacing(8);
    group(
        c::APPEARANCE,
        vec![
            choice(c::PALETTE, chips, t),
            layout.into(),
            larger.into(),
            motion.into(),
        ],
        t,
    )
}

/// A name and what it is, on one line.
fn fact<'a>(name: &'a str, value: String, t: &'static Tokens) -> El<'a> {
    row![
        container(text(name).size(13.5).color(t.soft)).width(190),
        text(value).size(13.5).color(t.strong).width(Fill)
    ]
    .spacing(12)
    .into()
}

fn account<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let me = app.model.me.as_ref();
    let known = |name: Option<&String>| {
        name.filter(|n| !n.trim().is_empty())
            .cloned()
            .unwrap_or_else(|| c::NOT_KNOWN.into())
    };
    let names = column![
        fact(c::ACCOUNT_NAME, known(me.map(|me| &me.account.name)), t),
        fact(c::COMPUTER_NAME, known(me.map(|me| &me.device.label)), t),
    ]
    .spacing(8);
    let site = words::site(app.model.demo);
    let leave: El<'a> = match app.disconnect() {
        None => row![quiet_button(
            c::DISCONNECT.into(),
            false,
            Message::Disconnect,
            t
        )]
        .into(),
        Some(Disconnect::Asking { waiting }) => column![
            text(c::disconnect_ask(*waiting, site))
                .size(13.5)
                .line_height(1.45)
                .color(t.strong),
            row![
                quiet_button(
                    c::DISCONNECT_YES.into(),
                    true,
                    Message::DisconnectConfirm,
                    t
                ),
                quiet_button(c::DISCONNECT_NO.into(), false, Message::DisconnectCancel, t),
            ]
            .spacing(8),
        ]
        .spacing(10)
        .into(),
        Some(Disconnect::Stopping | Disconnect::Telling) => note(c::DISCONNECT_STOPPING, t),
        Some(Disconnect::Forgetting) => note(c::FORGETTING, t),
        Some(Disconnect::Failed) => column![
            text(c::disconnect_failed(words::site_first(app.model.demo)))
                .size(13.5)
                .line_height(1.45)
                .color(t.strong),
            row![
                quiet_button(c::DISCONNECT.into(), false, Message::Disconnect, t),
                quiet_button(c::FORGET_HERE.into(), false, Message::ForgetHere, t),
                quiet_button(
                    "Open account page".into(),
                    false,
                    Message::OpenAccountPage,
                    t
                ),
            ]
            .spacing(8),
        ]
        .spacing(10)
        .into(),
    };
    group(c::ACCOUNT, vec![names.into(), leave], t)
}

/// The computers of the account, as the site last listed them; nothing
/// until it did (or from a site without the list).
fn computers<'a>(app: &'a App, t: &'static Tokens) -> Option<El<'a>> {
    let devices = app.model.devices.as_ref()?;
    let now = app.model.now;
    let mut rows: Vec<El<'a>> = devices
        .iter()
        .map(|d| {
            let mut name = row![text(d.label.clone()).size(14.5).color(t.strong)]
                .spacing(8)
                .align_y(Alignment::Center);
            if d.this {
                name = name.push(tag(c::THIS_ONE.into(), t));
            }
            let left = column![
                name,
                text(c::computer_about(d, app.model.offset))
                    .size(12.5)
                    .color(t.faint),
            ]
            .spacing(3)
            .width(Fill);
            // A dot and a word: never the colour alone.
            let (dot, ring, color) = match c::state(d, now) {
                c::State::Working => (t.live, t.live_ring, t.live),
                c::State::Idle => (t.accent, iced::Color::TRANSPARENT, t.soft),
                c::State::Offline => (t.faint, iced::Color::TRANSPARENT, t.faint),
            };
            let right = column![
                text(c::computer_sent(d)).size(13.5).color(t.soft),
                row![
                    crate::view::ring_dot(7.0, 3.0, dot, ring),
                    text(c::computer_seen(d, now)).size(12.5).color(color)
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            ]
            .spacing(3)
            .align_x(Alignment::End);
            row![left, right]
                .spacing(12)
                .align_y(Alignment::Center)
                .into()
        })
        .collect();
    rows.insert(
        0,
        text(c::summary(devices, now)).size(13).color(t.soft).into(),
    );
    rows.push(
        row![
            text(c::computers_remove(words::site(app.model.demo)))
                .size(13)
                .line_height(1.45)
                .color(t.soft)
                .width(Fill),
            quiet_button(
                "Open account page".into(),
                false,
                Message::OpenAccountPage,
                t
            ),
        ]
        .spacing(12)
        .align_y(Alignment::Center)
        .into(),
    );
    Some(group(c::COMPUTERS, rows, t))
}

fn data<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let mut rows: Vec<El<'a>> = app
        .folders()
        .iter()
        .enumerate()
        .map(|(i, folder)| {
            let size = match folder.size {
                Size::Measuring => c::FOLDER_SIZING.to_string(),
                Size::Missing => c::FOLDER_MISSING.to_string(),
                Size::Bytes(bytes) => words::megabytes(bytes),
            };
            let mut line = row![
                column![
                    text(folder.label).size(13.5).color(t.strong),
                    text(shown_path(&folder.path))
                        .size(11.5)
                        .font(MONO)
                        .color(t.faint),
                ]
                .spacing(3)
                .width(Fill),
                text(size).size(13.5).color(t.soft),
            ]
            .spacing(14)
            .align_y(Alignment::Center);
            if matches!(folder.size, Size::Bytes(_)) {
                line = line.push(show(i, t));
            }
            line.into()
        })
        .collect();
    rows.push(note(c::DATA_NOTE, t));
    group(c::DATA, rows, t)
}

/// "Show": the folder, in the system's file manager.
fn show<'a>(folder: usize, t: &'static Tokens) -> El<'a> {
    let press = Message::ShowFolder(folder);
    let show = button(text(c::SHOW).size(12.5).color(t.soft))
        .padding([4, 12])
        .on_press(press.clone())
        .style(move |_, status| button::Style {
            background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                .then(|| Background::from(t.pill)),
            text_color: t.soft,
            border: rounded(999.0),
            ..button::Style::default()
        });
    crate::keys::focusable(press, 999.0, t, show)
}

fn about<'a>(t: &'static Tokens) -> El<'a> {
    let facts = column![
        fact(
            c::VERSION,
            format!("{PRODUCT_NAME} {}", env!("CARGO_PKG_VERSION")),
            t
        ),
        fact(c::ENGINE, naturae_client::searches::engines(), t),
        fact(
            c::PROTOCOL,
            transit_protocol::PROTOCOL_VERSION.to_string(),
            t
        ),
        fact(c::LICENCE, env!("CARGO_PKG_LICENSE").into(), t),
        fact(c::FONTS, c::FONTS_VALUE.into(), t),
    ]
    .spacing(8);
    group(c::ABOUT_APP, vec![facts.into()], t)
}

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let mut body = column![
        eyebrow("This computer", t.faint),
        space().height(10),
        text(c::ABOUT).size(15).line_height(1.5).color(t.strong),
        space().height(22),
        work(app, t),
        searches(t),
        when(app, t),
        network(app, t),
        appearance(app, t),
        account(app, t),
    ];
    if let Some(list) = computers(app, t) {
        body = body.push(list);
    }
    let body = body.push(data(app, t)).push(about(t)).max_width(WIDTH);
    container(scroll(clear(body), t))
        .padding(iced::Padding {
            top: 10.0,
            right: 30.0,
            bottom: 0.0,
            left: 34.0,
        })
        .width(Fill)
        .height(Fill)
        .into()
}

//! The Now screen (mockup A): the last star whose report is finished, the
//! star in hand in a strip above it, and the counts. Each element follows
//! the plan's "Honest content" table: it shows what its source gives, and
//! says so in words when the source has nothing.
//!
//! The light curve and the fold of the strongest signal are drawn by a
//! later version (plan, Task 6); until then their places say so.

use iced::border::{Border, Radius};
use iced::widget::{button, column, container, rich_text, row, space, span, text};
use iced::{Alignment, Background, Color, Fill, FillPortion, Padding};

use crate::app::{App, Message};
use crate::model::{Count, Finished, InHand, Model, Status, Step, strongest};
use crate::style::{LIVE, LIVE_RING, NOW_RING, SANS_MEDIUM, SERIF, Tokens};
use crate::text as words;
use crate::view::{El, card, eyebrow, eyebrow_wrapping, note, ring_dot};

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    column![
        head(model, t),
        now_line(model, t),
        star_card(model, t),
        bottom_row(model, t)
    ]
    .spacing(18)
    .padding(Padding {
        top: 10.0,
        right: 34.0,
        bottom: 28.0,
        left: 34.0,
    })
    .width(Fill)
    .height(Fill)
    .into()
}

// ---------------------------------------------------------------- head

fn head<'a>(model: &'a Model, t: &'static Tokens) -> El<'a> {
    let shown = model.shown();
    let title = match shown {
        Some(star) => format!("TIC {}", star.tic),
        None => "No star searched yet".to_string(),
    };
    let heading: text::Rich<'a, (), Message> = rich_text![span(title)]
        .font(SERIF)
        .size(40)
        // The mockup's box is 44 px (1.1). The static Newsreader cut sits
        // lower in its box than the browser's variable font, so the box is
        // made 10 px shorter here and the 10 px go into the gap below.
        .line_height(iced::Pixels(34.0))
        .color(t.strong);
    let subtitle = text(match shown {
        Some(star) => subtitle(star),
        None => "No star has been searched on this computer since the app opened.".into(),
    })
    .size(15)
    .color(t.soft);

    row![
        column![
            eyebrow(&words::searched_ago(model), t.faint),
            // The serif's capitals and digits rise above its short line box.
            space().height(8),
            heading,
            space().height(10),
            subtitle
        ],
        space().width(Fill),
        row![pill(&model.status, t)]
            .push(action(&model.status, t))
            .spacing(10)
            .align_y(Alignment::Center),
    ]
    .align_y(Alignment::End)
    .into()
}

/// "TESS sector 1 · 18,259 measurements over 27.9 days", from the report.
fn subtitle(star: &Finished) -> String {
    let Some(report) = &star.report else {
        return format!("Searched in {:.1} s on this computer", star.wall_seconds);
    };
    let Some(first) = report.sectors.first() else {
        return "The report holds no sector".into();
    };
    let sectors: Vec<u16> = report.sectors.iter().map(|s| s.sector).collect();
    let mut line = format!("TESS {}", words::sectors(&sectors).unwrap_or_default());
    if first.status == transit_core::SectorStatus::InsufficientData {
        line.push_str(" · too few good measurements to search");
    } else {
        line.push_str(&format!(
            " · {} measurements over {:.1} days",
            words::thousands(first.n_points as u64),
            first.baseline_days
        ));
        if sectors.len() > 1 {
            line.push_str(&format!(" in sector {}", first.sector));
        }
    }
    line
}

/// The status pill: a dot and a word (never the colour alone).
fn pill<'a>(status: &Status, t: &'static Tokens) -> El<'a> {
    let (dot, ring) = match status {
        Status::Working => (LIVE, LIVE_RING),
        Status::Starting | Status::Pausing => (t.accent, NOW_RING),
        Status::Paused | Status::WaitingForStar { .. } => (t.faint, Color::TRANSPARENT),
        Status::Offline { .. } | Status::Held { .. } | Status::ComputeOff => {
            (t.faint, Color::TRANSPARENT)
        }
        _ => (t.accent, Color::TRANSPARENT),
    };
    row![
        ring_dot(8.0, 4.0, dot, ring),
        text(words::pill(status)).size(13).color(t.soft)
    ]
    .spacing(4)
    .align_y(Alignment::Center)
    .into()
}

fn action<'a>(status: &Status, t: &'static Tokens) -> Option<El<'a>> {
    let label = words::action(status)?;
    Some(
        button(text(label).size(14).font(SANS_MEDIUM).color(t.strong))
            .padding([9, 18])
            .on_press(Message::TogglePause)
            .style(move |_, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then(|| Background::from(t.pill)),
                text_color: t.strong,
                border: Border {
                    color: t.border,
                    width: 1.0,
                    radius: Radius::from(999.0),
                },
                ..button::Style::default()
            })
            .into(),
    )
}

// ---------------------------------------------------------------- now line

/// The star in hand and its steps, or, when there is none, what the work
/// is doing in one sentence.
fn now_line<'a>(model: &'a Model, t: &'static Tokens) -> El<'a> {
    let content: El<'a> = match model.strip() {
        Some(star) if model.status.is_running() => strip(star, t),
        _ => {
            let mut lines = column![text(words::status_line(model)).size(14).color(t.soft)];
            if let Some(detail) = words::status_detail(&model.status) {
                lines = lines.push(text(detail).size(12.5).color(t.faint));
            }
            row![
                container(eyebrow("Now", t.faint)).width(92),
                lines.spacing(4)
            ]
            .align_y(Alignment::Center)
            .into()
        }
    };
    container(content)
        .padding([12, 22])
        .width(Fill)
        .style(move |_| container::Style {
            border: Border {
                color: t.border,
                width: 1.0,
                radius: Radius::from(12.0),
            },
            ..container::Style::default()
        })
        .into()
}

fn strip<'a>(star: &'a InHand, t: &'static Tokens) -> El<'a> {
    let mut what = format!("TIC {}", star.tic);
    if let Some(sectors) = words::sectors(&star.sectors) {
        what.push_str(&format!(" · {sectors}"));
    }
    let mut about = column![text(what).size(14).color(t.strong)];
    if star.resumed {
        about = about.push(
            text("picked up from the files an earlier run kept")
                .size(12)
                .color(t.faint),
        );
    }
    let step = |this: Step| -> El<'a> {
        let (dot, color, ring): (El<'a>, Color, bool) = match this.cmp(&star.step) {
            std::cmp::Ordering::Less => (
                ring_dot(7.0, 0.0, t.blue, Color::TRANSPARENT),
                t.soft,
                false,
            ),
            std::cmp::Ordering::Equal => (ring_dot(7.0, 4.0, t.accent, NOW_RING), t.strong, true),
            std::cmp::Ordering::Greater => (
                ring_dot(7.0, 0.0, t.border, Color::TRANSPARENT),
                t.faint,
                false,
            ),
        };
        row![
            dot,
            text(words::step_name(this, star.step))
                .size(12.5)
                .color(color)
        ]
        .spacing(if ring { 3 } else { 7 })
        .align_y(Alignment::Center)
        .into()
    };
    row![
        container(eyebrow("In hand", t.faint)).width(92),
        about,
        space().width(Fill),
        row![step(Step::Download), step(Step::Search), step(Step::Send)]
            .spacing(18)
            .align_y(Alignment::Center),
    ]
    .align_y(Alignment::Center)
    .into()
}

// ---------------------------------------------------------------- the star

/// Where the light curve of the star shown goes. Until it is drawn, the
/// card gives what the report and the loop say of the search.
fn star_card<'a>(model: &'a Model, t: &'static Tokens) -> El<'a> {
    let body: El<'a> = match model.shown() {
        Some(star) => column![
            facts(star, words::site(model.demo), t),
            space().height(Fill),
            text("The brightness curve of the star is drawn here in a later version of the app.")
                .size(12.5)
                .color(t.faint),
        ]
        .height(Fill)
        .into(),
        None => container(text("Nothing to draw yet.").size(15).color(t.soft))
            .center(Fill)
            .into(),
    };
    card(
        t,
        column![
            eyebrow("Brightness of the star", t.faint),
            space().height(18),
            body
        ],
    )
    .padding(Padding {
        top: 20.0,
        right: 22.0,
        bottom: 16.0,
        left: 22.0,
    })
    .width(Fill)
    .height(Fill)
    .into()
}

/// What is known of the star shown, one line each: from its report and
/// from the loop's events.
fn facts<'a>(star: &'a Finished, site: &'static str, t: &'static Tokens) -> El<'a> {
    let mut rows: Vec<(&'static str, String)> = Vec::new();
    if let Some(report) = &star.report {
        for sector in &report.sectors {
            rows.push((
                "Sector",
                if sector.status == transit_core::SectorStatus::InsufficientData {
                    format!("{}: too few good measurements to search", sector.sector)
                } else {
                    format!(
                        "{}: {} measurements over {:.1} days",
                        sector.sector,
                        words::thousands(sector.n_points as u64),
                        sector.baseline_days
                    )
                },
            ));
        }
        rows.push((
            "Repeating dips",
            match report.periodic.len() {
                0 => "none found".into(),
                n => words::plural(n as u64, "signal", "signals"),
            },
        ));
        rows.push((
            "Single dips",
            match report.dips.len() {
                0 => "none found".into(),
                n => words::thousands(n as u64),
            },
        ));
        rows.push((
            "Changes by itself",
            match report.variables.first() {
                None => "no".into(),
                Some(v) => format!("yes, every {:.1} days", v.period_days),
            },
        ));
    } else {
        rows.push((
            "Signals",
            words::plural(star.signals as u64, "signal", "signals"),
        ));
    }
    rows.push((
        "Search",
        format!("{:.1} s on this computer", star.wall_seconds),
    ));
    rows.push((
        "Report",
        if star.sent {
            format!("checked here and sent to {site}")
        } else {
            format!("checked here, being sent to {site}")
        },
    ));
    column(rows.into_iter().map(|(label, value)| {
        row![
            container(eyebrow(label, t.faint)).width(190),
            text(value).size(14).color(t.soft),
        ]
        .align_y(Alignment::Center)
        .into()
    }))
    .spacing(12)
    .into()
}

// ---------------------------------------------------------------- counts

fn bottom_row<'a>(model: &'a Model, t: &'static Tokens) -> El<'a> {
    let today = model.today();
    let all = model.all_time();
    let agreement = model.agreement();
    let waiting = model.results_waiting();
    let agreement_caption = match (agreement, waiting) {
        (Count::Unknown, None) => "not known yet: the site has not answered".to_string(),
        (Count::Unknown, Some(w)) => format!(
            "no copy compared yet; {} waiting, your account",
            words::thousands(w)
        ),
        (_, Some(w)) if w > 0 => format!(
            "copies matching another computer, your account; {} waiting",
            words::thousands(w)
        ),
        _ => "copies matching another computer, your account".into(),
    };
    row![
        signal_card(model, t),
        stat(
            t,
            "Today",
            today,
            None,
            words::count_caption(today, "", "sent by this computer since the app opened"),
        ),
        stat(
            t,
            "All time",
            all,
            Some(if matches!(all, Count::Known { value: 1, .. }) {
                "star"
            } else {
                "stars"
            }),
            words::count_caption(
                all,
                "searched by your account",
                "searched by this computer since the app opened"
            ),
        ),
        stat(t, "Agreement", agreement, Some("%"), agreement_caption),
    ]
    .spacing(14)
    .height(136)
    .into()
}

/// The strongest periodic signal of the star shown, from its finished
/// report; before that, nothing but a sentence.
fn signal_card<'a>(model: &'a Model, t: &'static Tokens) -> El<'a> {
    let big = |s: String| {
        text(s)
            .font(SERIF)
            .size(24)
            .line_height(1.0)
            .color(t.strong)
    };
    let mut left = column![eyebrow("Strongest signal", t.faint), space().height(8)];
    match model.shown() {
        None => {
            left = left.push(
                text("Shown once the report of a star is finished.")
                    .size(14)
                    .color(t.soft),
            );
        }
        Some(Finished {
            report: Some(report),
            ..
        }) => match strongest(report) {
            Some(signal) => {
                let n = report.periodic.len() + report.dips.len();
                left = left
                    .push(big(format!("{:.2} days", signal.period_days)))
                    .push(space().height(6))
                    .push(note(
                        format!(
                            "dips {} deep, {} seen",
                            percent(signal.depth),
                            words::plural(u64::from(signal.n_transits), "time", "times")
                        ),
                        t,
                    ))
                    .push(note(
                        format!(
                            "SNR {:.1}; {} in this report",
                            signal.snr,
                            words::plural(n as u64, "signal", "signals")
                        ),
                        t,
                    ));
            }
            None => {
                left = left
                    .push(big("No repeating dip".into()))
                    .push(space().height(6))
                    .push(note("in this star.", t));
                let mut extra = Vec::new();
                if !report.dips.is_empty() {
                    extra.push(words::plural(
                        report.dips.len() as u64,
                        "single dip",
                        "single dips",
                    ));
                }
                if let Some(v) = report.variables.first() {
                    extra.push(format!(
                        "its brightness varies by itself (every {:.1} days)",
                        v.period_days
                    ));
                }
                if !extra.is_empty() {
                    left = left.push(note(extra.join("; "), t));
                }
            }
        },
        Some(star) => {
            left = left.push(big(words::plural(star.signals as u64, "signal", "signals")));
        }
    }
    let right = column![
        text(words::not_a_planet(model.experimental()))
            .size(13)
            .line_height(1.45)
            .color(t.soft),
        text("Most signals are stars eclipsing each other, spots, or noise of the telescope.")
            .size(12.5)
            .line_height(1.45)
            .color(t.faint),
    ]
    .spacing(4)
    .width(Fill);
    card(
        t,
        row![left.width(FillPortion(11)), right.width(FillPortion(9))]
            .spacing(18)
            .align_y(Alignment::Center),
    )
    .padding(Padding {
        top: 14.0,
        right: 18.0,
        bottom: 12.0,
        left: 18.0,
    })
    .width(FillPortion(308))
    .height(Fill)
    .into()
}

/// A relative depth as a percentage with three significant digits.
fn percent(depth: f64) -> String {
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

fn stat<'a>(
    t: &'static Tokens,
    label: &str,
    count: Count,
    unit: Option<&str>,
    caption: String,
) -> El<'a> {
    let value = match count {
        Count::Known { value, .. } => words::thousands(value),
        Count::Unknown => "—".into(),
    };
    let mut number = row![
        text(value)
            .font(SERIF)
            .size(30)
            .line_height(1.0)
            .color(t.strong)
    ]
    .spacing(6)
    .align_y(Alignment::End);
    if let (Some(unit), Count::Known { .. }) = (unit, count) {
        // Lifted a little so it sits on the number's baseline.
        number = number.push(
            container(text(unit.to_string()).size(13).color(t.faint)).padding(Padding {
                bottom: 4.0,
                ..Padding::ZERO
            }),
        );
    }
    card(
        t,
        column![
            eyebrow_wrapping(label, t.faint),
            space().height(6),
            number,
            space().height(6),
            text(caption).size(11.5).line_height(1.35).color(t.faint),
        ],
    )
    .padding([14, 16])
    .width(FillPortion(100))
    .height(Fill)
    .into()
}

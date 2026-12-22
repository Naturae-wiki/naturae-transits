//! My stars: the stars this app has searched on this computer, newest
//! first, from the app's history; and one of them opened, with its curve
//! when it was kept and the signals of its report (plan, "Honest
//! content").

use iced::border::{Border, Radius};
use iced::widget::{button, canvas, column, container, row, space, text};
use iced::{Alignment, Background, Fill, Length};
use time::UtcOffset;
use transit_protocol::MeResponse;
use uuid::Uuid;

use crate::app::{App, Message};
use crate::chart::{Guide, LightChart, Plot};
use crate::history::{History, Record, SectorPreview};
use crate::report_view::{self, Marks, Pattern};
use crate::screens::now::legend;
use crate::screens::signals::{self, rule, signal_row};
use crate::star_icon::{self, Look};
use crate::style::{SERIF, Tokens};
use crate::text as words;
use crate::view::{El, card, eyebrow, half, note, rounded};
use crate::wiki::view::{scroll, tag};

/// The widest the list gets.
const WIDTH: f32 = 784.0;
/// The height of an opened star's chart.
const CHART: f32 = 250.0;

/// One star of the list.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: Uuid,
    pub tic: u64,
    /// "sector 1 · 10 Dec 2026, 10:49 · searched in 2.3 s".
    pub about: String,
    /// What the search found, in words.
    pub result: String,
    /// What happened to the report.
    pub fate: String,
    /// How the star's icon is drawn.
    pub look: Option<Look>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Content {
    pub header: String,
    /// In place of the list, when it is empty.
    pub empty: Option<&'static str>,
    pub rows: Vec<Row>,
    /// The stars after those of `rows`.
    pub left: usize,
}

/// The campaign's title as the site lists it, else its name.
fn campaign(name: &str, me: Option<&MeResponse>) -> String {
    me.and_then(|me| me.campaigns.iter().find(|c| c.name == name))
        .map_or_else(|| name.to_string(), |c| c.title.clone())
}

/// "sector 1 · Known planets · 10 Dec 2026, 10:49 · searched in 2.3 s":
/// what the record has, and nothing where it has nothing. The list leaves
/// the campaign out (`with_campaign`): it is said on the opened star.
pub fn about(
    record: &Record,
    me: Option<&MeResponse>,
    offset: UtcOffset,
    with_campaign: bool,
) -> String {
    let mut parts = Vec::new();
    parts.extend(words::sectors(&record.sectors));
    if let Some(name) = record.campaign.as_ref().filter(|_| with_campaign) {
        parts.push(campaign(name, me));
    }
    if let Some(at) = record.finished_at() {
        parts.push(words::day_time(at, offset));
    }
    if let Some(seconds) = record.wall_seconds {
        parts.push(format!("searched in {seconds:.1} s"));
    }
    parts.join(" · ")
}

/// What happened to the report: once sent, what became of it among the
/// others' results, when the site said.
fn fate(record: &Record) -> String {
    if let Some(standing) = record.standing.as_ref().filter(|_| record.is_sent()) {
        return words::history::standing(standing);
    }
    record
        .outcome
        .as_ref()
        .map(words::history::outcome)
        .unwrap_or_default()
}

/// What the list shows. `account` is the count of stars the account has
/// searched, as the Now screen's "All time" has it: the site's answer and
/// what this computer sent since. `most` is how many stars are listed.
pub fn content(
    history: &History,
    me: Option<&MeResponse>,
    account: Option<u64>,
    offset: UtcOffset,
    demo: bool,
    most: usize,
) -> Content {
    let rows: Vec<Row> = history
        .records()
        .take(most)
        .map(|record| Row {
            id: record.id,
            tic: record.tic,
            about: about(record, me, offset, false),
            result: words::history::result(record),
            fate: fate(record),
            look: record.look,
        })
        .collect();
    Content {
        header: words::history::stars_header(account, demo),
        empty: rows.is_empty().then_some(words::history::STARS_EMPTY),
        left: history.len() - rows.len(),
        rows,
    }
}

/// Room on the right, so the scroll bar never lies over the content.
pub(crate) fn clear<'a>(content: impl Into<El<'a>>) -> El<'a> {
    container(content)
        .padding(iced::Padding {
            top: 0.0,
            right: 16.0,
            bottom: 18.0,
            left: 0.0,
        })
        .into()
}

fn frame<'a>(content: impl Into<El<'a>>) -> El<'a> {
    container(content)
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

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    if let Some(record) = app.star_open().and_then(|id| app.history.get(id)) {
        return star(app, record, t);
    }
    let model = &app.model;
    let content = content(
        &app.history,
        model.me.as_ref(),
        model.account_stars(),
        model.offset,
        model.demo,
        app.rows_shown,
    );
    let mut body = column![
        eyebrow("My stars", t.faint),
        space().height(10),
        text(content.header)
            .size(15)
            .line_height(1.5)
            .color(t.strong),
    ]
    .max_width(WIDTH);
    if app.history.failure().is_some() {
        body = body.push(space().height(6)).push(
            text(words::history::NOT_KEPT)
                .size(12.5)
                .line_height(1.45)
                .color(t.accent),
        );
    }
    body = body.push(space().height(18));
    match content.empty {
        Some(empty) => body = body.push(text(empty).size(15).color(t.soft)),
        None => {
            body =
                body.push(column(content.rows.into_iter().map(|star| star_row(star, t))).spacing(2))
        }
    }
    if content.left > 0 {
        body = body.push(more(content.left, t));
    }
    frame(scroll(clear(body), t))
}

/// The way to the rows after those shown.
pub(crate) fn more<'a>(left: usize, t: &'static Tokens) -> El<'a> {
    container(quiet_button(
        words::show_more(left),
        false,
        Message::ShowMore,
        t,
    ))
    .padding([14, 12])
    .into()
}

/// A star of the list; a click opens it.
fn star_row<'a>(star: Row, t: &'static Tokens) -> El<'a> {
    let left = column![
        text(format!("TIC {}", star.tic))
            .font(SERIF)
            .size(19)
            .color(t.strong),
        text(star.about).size(12.5).line_height(1.4).color(t.faint),
    ]
    .spacing(2)
    .width(Fill);
    let right = column![
        text(star.result).size(13.5).color(t.soft),
        text(star.fate).size(12.5).line_height(1.4).color(t.faint),
    ]
    .spacing(3)
    .align_x(Alignment::End)
    .max_width(280);
    let icon = star_icon::icon(star.look, t);
    let open = Message::OpenStar(star.id);
    let star = button(
        row![icon, left, right]
            .spacing(14)
            .align_y(Alignment::Center),
    )
    .width(Fill)
    .padding([9, 12])
    .on_press(open.clone())
    .style(move |_, status| button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| Background::from(half(t.pill))),
        text_color: t.strong,
        border: rounded(10.0),
        ..button::Style::default()
    });
    crate::keys::focusable(open, 10.0, t, star)
}

// ------------------------------------------------------------ one star

/// The sector of an opened star whose curve is drawn: the one chosen,
/// else that of its strongest repeating signal, else the first kept.
pub fn sector_of(record: &Record, chosen: Option<u16>) -> Option<u16> {
    let kept: Vec<u16> = record.preview.iter().flatten().map(|p| p.sector).collect();
    let strongest = record
        .periodic()
        .max_by(|a, b| a.snr.total_cmp(&b.snr))
        .map(|s| s.sector);
    chosen
        .filter(|s| kept.contains(s))
        .or(strongest.filter(|s| kept.contains(s)))
        .or(kept.first().copied())
}

/// The marks of the record's signals on the kept curve of one sector.
pub fn marks(record: &Record, preview: &SectorPreview) -> Marks {
    let end = preview.span_days;
    let pattern = record
        .periodic()
        .filter(|s| s.sector == preview.sector)
        .max_by(|a, b| a.snr.total_cmp(&b.snr))
        .and_then(|s| {
            let period = s.period_days?;
            Some(Pattern {
                period_days: period,
                depth: s.depth,
                days: report_view::dip_days(s.t0_btjd - preview.t0, period, end),
            })
        });
    let single = record
        .lone_dips()
        .filter(|s| s.sector == preview.sector)
        .map(|s| s.t0_btjd - preview.t0)
        .filter(|day| (0.0..=end).contains(day))
        .collect();
    Marks { pattern, single }
}

pub(crate) fn quiet_button<'a>(
    label: String,
    on: bool,
    message: Message,
    t: &'static Tokens,
) -> El<'a> {
    crate::keys::focusable(
        message.clone(),
        999.0,
        t,
        button(
            text(label)
                .size(12.5)
                .color(if on { t.strong } else { t.soft }),
        )
        .padding([4, 12])
        .on_press(message)
        .style(move |_, status| button::Style {
            background: (on || matches!(status, button::Status::Hovered | button::Status::Pressed))
                .then(|| Background::from(t.pill)),
            text_color: t.strong,
            border: Border {
                color: t.border,
                width: 1.0,
                radius: Radius::from(999.0),
            },
            ..button::Style::default()
        }),
    )
}

/// One star, opened: its curve with the marks of its report if the curve
/// was kept, and the signals of the report.
fn star<'a>(app: &'a App, record: &'a Record, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    // Back to where the star was opened from: My stars, or Signals.
    let head = crate::view::back_link(app.star_from().name().to_string(), Message::CloseStar, t);
    let mut body = column![
        head,
        space().height(2),
        text(format!("TIC {}", record.tic))
            .font(SERIF)
            .size(34)
            .line_height(1.15)
            .color(t.strong),
        space().height(4),
        text(about(record, model.me.as_ref(), model.offset, true))
            .size(14)
            .line_height(1.4)
            .color(t.soft),
        space().height(4),
    ];
    // What became of the report: in a full sentence when the site said,
    // else in a tag next to the result.
    let standing = record.standing.as_ref().filter(|_| record.is_sent());
    let mut result = row![text(words::history::result(record)).size(13).color(t.soft)]
        .spacing(10)
        .align_y(Alignment::Center);
    if standing.is_none() && !fate(record).is_empty() {
        result = result.push(tag(fate(record), t));
    }
    body = body.push(result.wrap());
    if let Some(standing) = standing {
        body = body.push(space().height(6)).push(
            text(words::history::standing_said(standing))
                .size(13)
                .line_height(1.5)
                .color(t.faint),
        );
    }
    body = body.push(space().height(16));

    // The curve, when it was kept.
    let sector = sector_of(record, app.star_sector());
    let preview = sector.and_then(|s| record.preview.iter().flatten().find(|p| p.sector == s));
    let chart: El<'a> = match preview {
        Some(preview) => {
            let marks = marks(record, preview);
            let mut top = row![eyebrow("Brightness of the star", t.faint)]
                .spacing(6)
                .align_y(Alignment::Center);
            let kept: Vec<u16> = record.preview.iter().flatten().map(|p| p.sector).collect();
            if kept.len() > 1 {
                top = top
                    .push(space().width(Fill))
                    .push(text("Sector").size(12.5).color(t.faint));
                for s in kept {
                    top = top.push(quiet_button(
                        s.to_string(),
                        Some(s) == sector,
                        Message::ShowStarSector(s),
                        t,
                    ));
                }
            }
            let guide = match &marks.pattern {
                Some(p) => Guide::depth(p.depth),
                None => Guide::level(&preview.bins),
            };
            let plot = Plot {
                bins: preview.bins.clone(),
                span: preview.span_days as f32,
                dips: marks
                    .pattern
                    .iter()
                    .flat_map(|p| p.days.iter().map(|d| *d as f32))
                    .collect(),
                single: marks.single.iter().map(|d| *d as f32).collect(),
                guide,
            };
            column![
                top,
                space().height(8),
                legend(record.signals.is_some(), &marks, t),
                space().height(8),
                canvas(LightChart {
                    plot,
                    tokens: t,
                    caches: &app.caches,
                })
                .width(Fill)
                .height(Length::Fixed(CHART)),
                space().height(6),
                text(format!(
                    "Sector {}: {} measurements over {:.1} days.",
                    preview.sector,
                    words::thousands(preview.n_points as u64),
                    preview.span_days
                ))
                .size(12.5)
                .color(t.faint),
            ]
            .into()
        }
        None => column![
            eyebrow("Brightness of the star", t.faint),
            space().height(8),
            text(words::history::NO_CURVE)
                .size(14)
                .line_height(1.45)
                .color(t.soft),
        ]
        .into(),
    };
    body = body
        .push(card(t, chart).padding([16, 20]).width(Fill))
        .push(space().height(14));

    // The signals of its report.
    let mut table = column![eyebrow("Signals of its report", t.faint)];
    let rows: Vec<signals::Row> = record
        .signals
        .iter()
        .flatten()
        .map(|signal| signals::Row {
            id: record.id,
            tic: record.tic,
            sector: signal.sector,
            kind: words::history::signal_kind(signal),
            numbers: signals::numbers(signal),
            flags: report_view::describe_flags(&signal.flags),
            date: String::new(),
        })
        .collect();
    // The sector is said only when the report has more than one.
    let sectors = rows
        .first()
        .is_none_or(|first| rows.iter().any(|r| r.sector != first.sector));
    if rows.is_empty() {
        let why = match (&record.analysed_at, &record.signals) {
            (None, _) => words::history::NO_REPORT,
            (Some(_), None) => words::history::REPORT_UNREAD,
            (Some(_), Some(_)) => words::history::NO_SIGNAL,
        };
        table = table
            .push(space().height(8))
            .push(text(why).size(14).color(t.soft));
    }
    for (i, signal) in rows.into_iter().enumerate() {
        if i > 0 {
            table = table.push(rule(t));
        }
        table = table.push(signal_row(None, sectors, signal, t));
    }
    body = body
        .push(card(t, table).padding([16, 20]).width(Fill))
        .push(space().height(12))
        .push(note(
            words::not_a_planet(record.experimental.or(model.experimental())),
            t,
        ));
    frame(scroll(clear(body.max_width(WIDTH + 80.0)), t))
}

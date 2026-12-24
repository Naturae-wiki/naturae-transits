//! The Now screen (mockup A): the last star whose report is finished, the
//! star in hand in a strip above it, and the counts. Each element follows
//! the plan's "Honest content" table: it shows what its source gives, and
//! says so in words when the source has nothing.
//!
//! The chart is the light curve of the star shown, from the bytes the loop
//! downloaded (the same the engine read), cleaned and binned by the app;
//! its marks and the fold of the strongest signal come only from the
//! finished report.

use iced::border::{Border, Radius};
use iced::widget::{
    button, canvas, column, container, responsive, rich_text, row, space, span, text,
};
use iced::{Alignment, Background, Color, Fill, FillPortion, Length, Padding};

use crate::app::{App, Message};
use crate::chart::{FoldChart, Glyph, GlyphMark, Guide, LightChart, Plot};
use crate::history::Record;
use crate::model::{Count, Curves, Finished, InHand, Model, Status, Step};
use crate::preview::{self, Preview, SectorCurve};
use crate::report_view::{self, Marks, Strongest};
use crate::settings::Layout;
use crate::style::{NOW_RING, SANS_MEDIUM, SERIF, Tokens};
use crate::text as words;
use crate::view::{El, card, eyebrow, eyebrow_wrapping, note, ring_dot};

/// Below this width of the screen (the window without the sidebar) the
/// cards of the bottom row are too narrow for their words on three lines:
/// the row is made taller and the count cards a little wider.
const NARROW: f32 = 880.0;
/// Below this height the gaps between the parts are smaller, so the chart
/// keeps its room in a short window.
const SHORT: f32 = 620.0;

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    if app.settings().layout == Layout::Simple {
        return super::simple::view(app, t);
    }
    let model = &app.model;
    responsive(move |size| {
        let narrow = size.width < NARROW;
        let short = size.height < SHORT;
        let mut parts = column![head(app, t), now_line(model, t)];
        if let Some(card) = how_this_works(app, short, t) {
            parts = parts.push(card);
        }
        parts
            .push(star_card(app, t))
            .push(bottom_row(app, narrow, t))
            .spacing(if short { 12 } else { 18 })
            .padding(Padding {
                top: 10.0,
                right: 34.0,
                bottom: if short { 18.0 } else { 28.0 },
                left: 34.0,
            })
            .width(Fill)
            .height(Fill)
            .into()
    })
    .into()
}

// ---------------------------------------------------------------- head

/// The newest star this computer searched and sent, from the app's
/// history: what the screen shows while no star is finished in this run.
pub(crate) fn last_searched(app: &App) -> Option<&Record> {
    app.history
        .records()
        .filter(|r| r.is_sent() && r.preview.as_ref().is_some_and(|p| !p.is_empty()))
        .max_by_key(|r| r.finished_at())
}

fn head<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    let shown = model.shown();
    let last = shown.is_none().then(|| last_searched(app)).flatten();
    let title = match (shown, last) {
        (Some(star), _) => format!("TIC {}", star.tic),
        (None, Some(record)) => format!("TIC {}", record.tic),
        (None, None) if model.account_stars().is_some_and(|n| n > 0) => {
            "Waiting for a star".to_string()
        }
        (None, None) => "No star searched yet".to_string(),
    };
    let heading: text::Rich<'a, (), Message> = rich_text![span(title)]
        .font(SERIF)
        .size(40)
        // The mockup's box is 44 px (1.1). The static Newsreader cut sits
        // lower in its box than the browser's variable font, so the box is
        // made 10 px shorter here and the 10 px go into the gap below.
        .line_height(iced::Pixels(34.0))
        .color(t.strong);
    let subtitle = text(match (shown, last) {
        (Some(star), _) => subtitle(star, model.sector_shown()),
        (None, Some(record)) => super::stars::about(record, model.me.as_ref(), model.offset, true),
        (None, None) => "No star has been searched on this computer yet.".into(),
    })
    .size(15)
    .color(t.soft);

    row![
        column![
            eyebrow(
                &if last.is_some() {
                    words::LAST_SEARCHED_HERE.to_string()
                } else {
                    words::searched_ago(model)
                },
                t.faint
            ),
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

/// "TESS sector 1 · 18,259 measurements over 27.9 days", from the report;
/// with several sectors, the numbers are those of the sector on screen.
fn subtitle(star: &Finished, shown: Option<u16>) -> String {
    let Some(report) = &star.report else {
        return format!("Searched in {:.1} s on this computer", star.wall_seconds);
    };
    let Some(first) = shown
        .and_then(|n| report.sectors.iter().find(|s| s.sector == n))
        .or(report.sectors.first())
    else {
        return "The report holds no sector".into();
    };
    let sectors: Vec<u16> = report.sectors.iter().map(|s| s.sector).collect();
    let mut line = format!("TESS {}", words::sectors(&sectors).unwrap_or_default());
    if first.status == transit_core::SectorStatus::InsufficientData {
        line.push_str(" · too few good measurements to search");
        if sectors.len() > 1 {
            line.push_str(&format!(" in sector {}", first.sector));
        }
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
pub(crate) fn pill<'a>(status: &Status, t: &'static Tokens) -> El<'a> {
    let (dot, ring) = match status {
        Status::Working => (t.live, t.live_ring),
        Status::Starting | Status::Pausing => (t.accent, NOW_RING),
        Status::Paused
        | Status::Rule(_)
        | Status::DailyLimit { .. }
        | Status::WaitingForStar { .. } => (t.faint, Color::TRANSPARENT),
        Status::Offline { .. }
        | Status::SlowedDown { .. }
        | Status::Held { .. }
        | Status::ComputeOff => (t.faint, Color::TRANSPARENT),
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

pub(crate) fn action<'a>(status: &Status, t: &'static Tokens) -> Option<El<'a>> {
    let label = words::action(status)?;
    let message = if *status == Status::Disconnected {
        Message::ConnectAgain
    } else if matches!(status, Status::DailyLimit { .. }) {
        Message::Nav(crate::app::Screen::Computer)
    } else if words::opens_account_page(status) {
        Message::OpenAccountPage
    } else {
        Message::TogglePause
    };
    Some(crate::keys::focusable(
        message.clone(),
        999.0,
        t,
        button(text(label).size(14).font(SANS_MEDIUM).color(t.strong))
            .padding([9, 18])
            .on_press(message)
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
            }),
    ))
}

// ---------------------------------------------------------------- now line

/// The star in hand and its steps, or, when there is none, what the work
/// is doing in one sentence.
fn now_line<'a>(model: &'a Model, t: &'static Tokens) -> El<'a> {
    let content: El<'a> = match model.strip() {
        Some(star) if model.status.is_running() => strip(star, t),
        _ => {
            let mut lines = column![text(words::status_line(model)).size(14).color(t.soft)];
            if let Some(detail) = words::status_detail(model) {
                lines = lines.push(text(detail).size(12.5).color(t.faint));
            }
            let mut line = row![
                container(eyebrow("Now", t.faint)).width(92),
                lines.spacing(4)
            ]
            .align_y(Alignment::Center);
            // The button beside the status opens the account page; asking
            // the site again is here.
            if words::opens_account_page(&model.status) {
                line = line.push(space().width(Fill)).push(crate::keys::focusable(
                    Message::TogglePause,
                    999.0,
                    t,
                    button(text("Try again").size(13).color(t.strong))
                        .padding([5, 12])
                        .on_press(Message::TogglePause)
                        .style(move |_, status| button::Style {
                            background: matches!(
                                status,
                                button::Status::Hovered | button::Status::Pressed
                            )
                            .then(|| Background::from(t.pill)),
                            text_color: t.strong,
                            border: Border {
                                color: t.border,
                                width: 1.0,
                                radius: Radius::from(999.0),
                            },
                            ..button::Style::default()
                        }),
                ));
            }
            line.into()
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
    } else if star.step == Step::Search
        && let Curves::Ready(curves) = &star.curves
        && let Some((lo, hi)) = report_view::period_range(curves.previews())
    {
        about = about.push(text(words::trying_periods(lo, hi)).size(12).color(t.faint));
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

// ---------------------------------------------------------------- how this works

/// The few wiki pages that explain the search (plan, decision W13): the
/// same whatever the star and its result, outside the result's cards.
/// Nothing when the site's lists are not known.
fn how_this_works<'a>(app: &'a App, short: bool, t: &'static Tokens) -> Option<El<'a>> {
    let links = app.how_this_works();
    if links.is_empty() {
        return None;
    }
    let title = crate::wiki::explain::TITLE;
    let mut line = row![if short {
        container(eyebrow(title, t.faint)).padding(Padding {
            right: 12.0,
            ..Padding::ZERO
        })
    } else {
        container(eyebrow_wrapping(title, t.faint)).width(92)
    }]
    .align_y(Alignment::Center);
    for link in links {
        // No status tag here: the page says it once it is opened.
        let name = row![
            text(link.title)
                .size(13.5)
                .font(SANS_MEDIUM)
                .wrapping(text::Wrapping::None)
                .color(t.strong),
            text("\u{2197}").size(12).color(t.faint),
        ]
        .spacing(5)
        .align_y(Alignment::Center);
        // In a short window the titles alone, on one line: the chart
        // keeps its room. The sentence of each is in a taller window.
        let label: El<'a> = if short {
            name.into()
        } else {
            column![
                name,
                text(link.sentence)
                    .size(12)
                    .line_height(1.35)
                    .color(t.faint)
            ]
            .spacing(2)
            .into()
        };
        let press = Message::Read(crate::wiki::Msg::Open(link.id));
        let open = button(label)
            .padding(if short { [2, 8] } else { [5, 10] })
            .width(if short {
                Length::Shrink
            } else {
                Length::FillPortion(1)
            })
            .on_press(press.clone())
            .style(move |_, status| button::Style {
                background: matches!(status, button::Status::Hovered | button::Status::Pressed)
                    .then(|| Background::from(t.pill)),
                text_color: t.strong,
                border: Border {
                    radius: Radius::from(10.0),
                    ..Border::default()
                },
                ..button::Style::default()
            });
        line = line.push(crate::keys::focusable(press, 10.0, t, open));
    }
    Some(
        container(line)
            .padding(Padding {
                top: 0.0,
                right: 12.0,
                bottom: 0.0,
                left: 22.0,
            })
            .width(Fill)
            .clip(true)
            .into(),
    )
}

// ---------------------------------------------------------------- the star

/// The light curve of the star shown, with the marks of its report, and
/// what is known of it under the chart (beside it, in a short window).
fn star_card<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    let title = || eyebrow("Brightness of the star", t.faint);
    let content: El<'a> = match model.shown() {
        Some(star) => {
            let sector = model.sector_shown();
            let site = words::site(model.demo);
            responsive(move |size| {
                // A narrow card puts the legend on a line of its own.
                let narrow = size.width < 780.0;
                let mut top = row![title(), space().width(Fill)]
                    .spacing(16)
                    .align_y(Alignment::Center);
                let legend = chart_parts(star, sector)
                    .ok()
                    .map(|(_, marks)| legend(star.report.is_some(), &marks, t));
                let mut under: Option<El<'a>> = None;
                match legend {
                    Some(l) if narrow => under = Some(l),
                    Some(l) => top = top.push(l),
                    None => {}
                }
                if let Some(switcher) = sector_switcher(star, sector, t) {
                    top = top.push(switcher);
                }
                let mut head = column![top].spacing(8);
                if let Some(l) = under {
                    head = head.push(l);
                }
                let head_height = if narrow { 52.0 } else { 26.0 };
                // Under the chart the facts take about 90 points; when the
                // chart would be squeezed by them, they go beside it, and in
                // a very short card only those not shown elsewhere stay (the
                // sector's numbers are in the subtitle, the repeating dips
                // in the strongest signal's card).
                let room = size.height - head_height;
                let body: El<'a> = if room >= 270.0 {
                    column![
                        chart_body(&app.caches, star, sector, t),
                        space().height(12),
                        facts(star, sector, site, 3, t).all(true),
                    ]
                    .into()
                } else {
                    row![
                        chart_body(&app.caches, star, sector, t),
                        container(facts(star, sector, site, 2, t).all(room >= 170.0)).width(320),
                    ]
                    .spacing(20)
                    .into()
                };
                column![head, space().height(10), body].into()
            })
            .into()
        }
        None => match last_searched(app) {
            Some(record) => record_chart(app, record, t),
            None => column![
                title(),
                container(text(words::chart::NOTHING_YET).size(15).color(t.soft)).center(Fill)
            ]
            .into(),
        },
    };
    card(t, content)
        .padding(Padding {
            top: 18.0,
            right: 22.0,
            bottom: 14.0,
            left: 22.0,
        })
        .width(Fill)
        .height(Fill)
        .into()
}

/// The kept curve of a star of the history, with the marks of its report,
/// in the sector of its strongest signal.
fn record_chart<'a>(app: &'a App, record: &'a Record, t: &'static Tokens) -> El<'a> {
    let sector = super::stars::sector_of(record, None);
    let Some(preview) =
        sector.and_then(|s| record.preview.iter().flatten().find(|p| p.sector == s))
    else {
        return column![eyebrow("Brightness of the star", t.faint)].into();
    };
    let marks = super::stars::marks(record, preview);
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
        row![
            eyebrow("Brightness of the star", t.faint),
            space().width(Fill),
            legend(record.signals.is_some(), &marks, t)
        ]
        .spacing(16)
        .align_y(Alignment::Center),
        space().height(10),
        canvas(LightChart {
            plot,
            tokens: t,
            caches: &app.caches,
        })
        .width(Fill)
        .height(Fill),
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

/// The curve of `sector` and the report's marks on it; or, when there is
/// no curve to draw, why, in words.
fn chart_parts(star: &Finished, sector: Option<u16>) -> Result<(&Preview, Marks), String> {
    let curves = match &star.curves {
        Curves::Resumed => return Err(words::chart::RESUMED.into()),
        Curves::Reading => return Err(words::chart::READING.into()),
        Curves::Ready(curves) => curves,
    };
    let Some(sector) = sector else {
        return Err(words::chart::NOTHING_YET.into());
    };
    let preview = match curves.sectors.iter().find(|(s, _)| *s == sector) {
        Some((_, SectorCurve::Ready(p))) => p,
        Some((_, SectorCurve::TooFew)) => return Err(words::chart::too_few(sector)),
        Some((_, SectorCurve::Unreadable(why))) => {
            return Err(words::chart::unreadable(sector, why));
        }
        None => return Err(words::chart::not_downloaded(sector)),
    };
    let marks = star
        .report
        .as_ref()
        .map(|r| report_view::marks(r, preview))
        .unwrap_or_default();
    Ok((preview, marks))
}

/// The chart of `sector`, or the sentence that takes its place.
pub(crate) fn chart_body<'a>(
    caches: &'a crate::chart::Caches,
    star: &Finished,
    sector: Option<u16>,
    t: &'static Tokens,
) -> El<'a> {
    let (preview, marks) = match chart_parts(star, sector) {
        Ok(parts) => parts,
        Err(line) => {
            return container(text(line).size(14).line_height(1.45).color(t.soft))
                .padding([0, 40])
                .center(Fill)
                .into();
        }
    };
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
    canvas(LightChart {
        plot,
        tokens: t,
        caches,
    })
    .width(Fill)
    .height(Fill)
    .into()
}

/// What the marks mean; or, without any, why.
pub(crate) fn legend<'a>(has_report: bool, marks: &Marks, t: &'static Tokens) -> El<'a> {
    let item = |glyph: Glyph, words: String| -> El<'a> {
        row![
            canvas(GlyphMark { glyph, tokens: t })
                .width(Length::Fixed(14.0))
                .height(Length::Fixed(12.0)),
            text(words).size(12.5).color(t.soft)
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into()
    };
    let mut items: Vec<El<'a>> = Vec::new();
    if let Some(p) = &marks.pattern {
        items.push(item(Glyph::Dip, words::pattern_legend(p.period_days)));
        items.push(item(Glyph::Guide, words::depth_legend(p.depth)));
    }
    if !marks.single.is_empty() {
        items.push(item(Glyph::Single, words::SINGLE_DIP_LEGEND.into()));
    }
    if items.is_empty() {
        let why = if has_report {
            words::chart::NO_SIGNAL
        } else {
            words::chart::NO_REPORT
        };
        items.push(text(why).size(12.5).color(t.faint).into());
    }
    row(items).spacing(16).align_y(Alignment::Center).into()
}

/// One button per sector when the star has several.
fn sector_switcher<'a>(star: &Finished, shown: Option<u16>, t: &'static Tokens) -> Option<El<'a>> {
    let sectors: Vec<u16> = match &star.curves {
        Curves::Ready(c) => c.sector_list(),
        _ => star
            .report
            .as_ref()
            .map(|r| r.sectors.iter().map(|s| s.sector).collect())
            .unwrap_or_default(),
    };
    if sectors.len() < 2 {
        return None;
    }
    let buttons = sectors.into_iter().map(|sector| {
        let on = Some(sector) == shown;
        let choice =
            button(
                text(sector.to_string())
                    .size(12.5)
                    .color(if on { t.strong } else { t.soft }),
            )
            .padding([3, 10])
            .on_press(Message::ShowSector(sector))
            .style(move |_, status| button::Style {
                background: (on || matches!(status, button::Status::Hovered))
                    .then(|| Background::from(t.pill)),
                text_color: t.strong,
                border: Border {
                    color: t.border,
                    width: 1.0,
                    radius: Radius::from(999.0),
                },
                ..button::Style::default()
            });
        crate::keys::focusable(Message::ShowSector(sector), 999.0, t, choice)
    });
    Some(
        row![text("Sector").size(12.5).color(t.faint)]
            .extend(buttons)
            .spacing(6)
            .align_y(Alignment::Center)
            .into(),
    )
}

/// What is known of the star shown, in a row under the chart: from its
/// report (the sector on screen) and from the loop's events.
struct Facts {
    /// (label, value, shown elsewhere on the screen too)
    cells: Vec<(String, String, bool)>,
    per_row: usize,
    t: &'static Tokens,
}

fn facts(
    star: &Finished,
    sector: Option<u16>,
    site: &'static str,
    per_row: usize,
    t: &'static Tokens,
) -> Facts {
    let mut cells: Vec<(String, String)> = Vec::new();
    if let Some(report) = &star.report {
        let summary = sector
            .and_then(|n| report.sectors.iter().find(|s| s.sector == n))
            .or(report.sectors.first());
        if let Some(s) = summary {
            cells.push((
                format!("Sector {}", s.sector),
                if s.status == transit_core::SectorStatus::InsufficientData {
                    "too few good measurements".into()
                } else {
                    format!(
                        "{} measurements, {:.1} days",
                        words::thousands(s.n_points as u64),
                        s.baseline_days
                    )
                },
            ));
        }
        cells.push((
            "Repeating dips".into(),
            match report.periodic.len() {
                0 => "none found".into(),
                n => words::plural(n as u64, "signal", "signals"),
            },
        ));
        let on_pattern = report.dips.iter().filter(|d| d.matches_periodic).count();
        cells.push((
            "Single dips".into(),
            match (report.dips.len(), on_pattern) {
                (0, _) => "none found".into(),
                (n, 0) => words::thousands(n as u64),
                (n, m) if m == n => format!("{}, all on the pattern", words::thousands(n as u64)),
                (n, m) => format!("{n}, {m} on the pattern"),
            },
        ));
        cells.push((
            "Changes by itself".into(),
            match report.variables.first() {
                None => "no".into(),
                Some(v) => format!("yes, every {:.1} days", v.period_days),
            },
        ));
    } else {
        cells.push((
            "Signals".into(),
            words::plural(star.signals as u64, "signal", "signals"),
        ));
    }
    cells.push((
        "Search".into(),
        format!("{:.1} s on this computer", star.wall_seconds),
    ));
    cells.push((
        "Report".into(),
        if star.sent {
            format!("checked here, sent to {site}")
        } else {
            format!("checked here, being sent to {site}")
        },
    ));
    // The first two (the sector's numbers, the repeating dips) are on the
    // screen elsewhere as well.
    let with_report = star.report.is_some();
    let cells = cells
        .into_iter()
        .enumerate()
        .map(|(i, (label, value))| (label, value, with_report && i < 2))
        .collect();
    Facts { cells, per_row, t }
}

impl Facts {
    /// `per_row` to a row, the label over the value; `all` false leaves
    /// out the facts shown elsewhere.
    fn all<'a>(self, all: bool) -> El<'a> {
        let t = self.t;
        let cell = |(label, value): (String, String)| -> El<'a> {
            column![
                eyebrow(&label, t.faint),
                space().height(4),
                text(value).size(13).color(t.soft),
            ]
            .width(FillPortion(1))
            .into()
        };
        let mut rows = column![].spacing(10);
        let mut cells = self
            .cells
            .into_iter()
            .filter(|c| all || !c.2)
            .map(|(l, v, _)| (l, v))
            .peekable();
        while cells.peek().is_some() {
            let mut line = row![].spacing(16);
            for _ in 0..self.per_row {
                line = match cells.next() {
                    Some(c) => line.push(cell(c)),
                    None => line.push(space().width(FillPortion(1))),
                };
            }
            rows = rows.push(line);
        }
        rows.into()
    }
}

// ---------------------------------------------------------------- counts

/// The strongest signal and the three counts. `narrow`: see [`NARROW`].
fn bottom_row<'a>(app: &'a App, narrow: bool, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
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
            "your account's copies that matched; {} waiting",
            words::thousands(w)
        ),
        _ => "copies matching another computer, your account".into(),
    };
    // The count cards' share of the row, to the signal card's 308.
    let share = if narrow { 108 } else { 100 };
    let stat = |label: &str, count: Count, unit: Option<&str>, caption: String| {
        stat(t, label, count, unit, caption, share, narrow)
    };
    row![
        signal_card(app, narrow, t),
        stat(
            "Today",
            today,
            None,
            words::count_caption(today, "", "sent by this computer today"),
        ),
        stat(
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
        stat("Agreement", agreement, Some("%"), agreement_caption),
    ]
    .spacing(14)
    // Three lines of caption in a count card; five in a narrow one.
    .height(if narrow { 166 } else { 136 })
    .into()
}

/// The strongest periodic signal of the star shown, from its finished
/// report, and its dips folded on its period; before that, a sentence.
fn signal_card<'a>(app: &'a App, narrow: bool, t: &'static Tokens) -> El<'a> {
    let model = &app.model;
    let big = |s: String| {
        text(s)
            .font(SERIF)
            .size(24)
            .line_height(1.0)
            .color(t.strong)
    };
    let small = |s: String| text(s).size(12).line_height(1.35).color(t.faint);
    let mut left = column![eyebrow("Strongest signal", t.faint), space().height(8)];
    // The fold of the signal, when there is one; the side bar's campaign
    // card says that a signal is not a planet.
    let mut right: Option<El<'a>> = None;
    match model.shown() {
        None => match last_searched(app) {
            Some(record) => match record.periodic().max_by(|a, b| a.snr.total_cmp(&b.snr)) {
                Some(signal) => {
                    if let Some(period) = signal.period_days {
                        left = left.push(big(format!("{period:.2} days")));
                    }
                    let mut line = vec![format!("{} deep", words::percent(signal.depth))];
                    if let Some(n) = signal.n_transits {
                        line.push(words::plural(u64::from(n), "dip", "dips"));
                    }
                    line.push(format!("SNR {:.1}", signal.snr));
                    left = left.push(space().height(6)).push(note(line.join(" · "), t));
                    if let Some(flags) = words::flags_line(&signal.flags) {
                        left = left.push(small(flags));
                    }
                }
                None => {
                    left = left
                        .push(big("No repeating dip".into()))
                        .push(space().height(6))
                        .push(note("in this star.", t));
                }
            },
            None => {
                left = left.push(
                    text("Shown once the report of a star is finished.")
                        .size(14)
                        .color(t.soft),
                );
            }
        },
        Some(
            star @ Finished {
                report: Some(report),
                ..
            },
        ) => match Strongest::from_report(report) {
            Some(signal) => {
                left = left
                    .push(big(format!("{:.2} days", signal.period_days)))
                    .push(space().height(6))
                    .push(note(
                        format!(
                            "{} deep · {} · SNR {:.1}",
                            words::percent(signal.depth),
                            words::plural(u64::from(signal.n_transits), "dip", "dips"),
                            signal.snr,
                        ),
                        t,
                    ));
                // One short line for the flags, whatever their number:
                // each is said in full on My stars and on Signals.
                if let Some(flags) = words::flags_line(&signal.flags) {
                    left = left.push(small(flags));
                }
                right = fold_of(app, star, &signal, t);
            }
            None => {
                left = left
                    .push(big("No repeating dip".into()))
                    .push(space().height(6))
                    .push(note("in this star.", t));
                let extra = words::no_signal_detail(
                    report.dips.len(),
                    report.variables.first().map(|v| v.period_days),
                );
                if let Some(extra) = extra {
                    left = left.push(note(extra, t));
                }
            }
        },
        Some(star) => {
            left = left.push(big(words::plural(star.signals as u64, "signal", "signals")));
        }
    }
    card(
        t,
        // In a narrow card the words get more of it than the fold.
        match right {
            Some(right) => row![
                left.width(FillPortion(if narrow { 13 } else { 11 })),
                container(right).width(FillPortion(if narrow { 8 } else { 10 }))
            ]
            .spacing(18)
            .align_y(Alignment::Center),
            None => row![left.width(Fill)].align_y(Alignment::Center),
        },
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

/// The dips of `signal` folded on its period, from the curve of its
/// sector; `None` when that curve is not there.
fn fold_of<'a>(
    app: &'a App,
    star: &Finished,
    signal: &Strongest,
    t: &'static Tokens,
) -> Option<El<'a>> {
    let Curves::Ready(curves) = &star.curves else {
        return None;
    };
    let p: &Preview = curves.ready(signal.sector)?;
    let half = preview::fold_half_hours(signal.duration_days);
    let points = preview::fold(p, signal.period_days, signal.t0_btjd, half);
    if points.len() < 3 {
        return None;
    }
    let chart = canvas(FoldChart {
        points,
        half_hours: half as f32,
        depth_ppm: (signal.depth * 1e6) as f32,
        tokens: t,
        caches: &app.caches,
    })
    .width(Fill)
    .height(Fill);
    Some(
        column![
            chart,
            text(words::chart::folded(
                signal.n_transits,
                signal.period_days,
                (curves.sectors.len() > 1).then_some(signal.sector),
            ))
            .size(11.5)
            .color(t.faint)
        ]
        .spacing(4)
        .height(Fill)
        .into(),
    )
}

fn stat<'a>(
    t: &'static Tokens,
    label: &str,
    count: Count,
    unit: Option<&str>,
    caption: String,
    share: u16,
    narrow: bool,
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
    .padding([14, if narrow { 12 } else { 16 }])
    .width(FillPortion(share))
    .height(Fill)
    .into()
}

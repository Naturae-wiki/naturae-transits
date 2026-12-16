//! Search: a field, and the pages the site finds for what is typed.
//!
//! The site is asked [`DEBOUNCE`] after the last letter, not at each one;
//! Enter asks at once, or opens the first result when there is one. An
//! answer that comes after the text changed is dropped.

use std::time::{Duration, Instant};

use iced::border::{Border, Radius};
use iced::widget::{column, space, text, text_input};
use iced::{Background, Color, Fill};
use naturae_wiki::types::SearchHit;

use crate::app::{App, Message};
use crate::style::Tokens;
use crate::text as words;
use crate::view::El;
use crate::wiki::view::{failure_note, inset, page_row, scroll};
use crate::wiki::{Failure, Msg, status_tag};

/// The wait after the last letter before the site is asked.
pub const DEBOUNCE: Duration = Duration::from_millis(250);
/// The most results asked for (the site's own cap).
pub const LIMIT: u32 = naturae_wiki::api::SEARCH_LIMIT;
/// The longest text the field keeps, in bytes (the client's own limit).
const MAX_QUERY_BYTES: usize = 200;
/// The search field, to give it the keyboard.
pub const FIELD: &str = "wiki-search";

/// What the site found, and for which text.
#[derive(Debug, Clone, PartialEq)]
pub struct Found {
    pub query: String,
    pub hits: Vec<SearchHit>,
}

#[derive(Debug, Clone, Default)]
pub struct Search {
    /// The field's text.
    pub query: String,
    /// When the text last changed, while the site was not yet asked.
    changed: Option<Instant>,
    /// The number of the last search asked: an answer to an older one is
    /// dropped.
    asked: u64,
    /// The site was asked and has not answered.
    pub searching: bool,
    /// The last answer.
    pub found: Option<Found>,
    pub failure: Option<Failure>,
}

impl Search {
    /// A search already answered (screenshots).
    pub fn answered(query: &str, hits: Vec<SearchHit>) -> Self {
        Self {
            query: query.to_string(),
            found: Some(Found {
                query: query.trim().to_string(),
                hits,
            }),
            ..Self::default()
        }
    }

    /// The person typed: the wait starts again, and an answer on its way
    /// is for a text that is gone.
    pub fn typed(&mut self, mut text: String, now: Instant) {
        let mut end = text.len().min(MAX_QUERY_BYTES);
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
        if text.trim() == self.query.trim() {
            // Only spaces changed: the same search.
            self.query = text;
            return;
        }
        self.query = text;
        self.searching = false;
        self.failure = None;
        if self.query.trim().is_empty() {
            self.changed = None;
            self.found = None;
        } else {
            self.changed = Some(now);
        }
    }

    /// Whether a search is due once the wait is over.
    pub fn waiting(&self) -> bool {
        self.changed.is_some()
    }

    /// The search to ask now, if the wait after the last letter is over:
    /// its number and its text.
    pub fn due(&mut self, now: Instant) -> Option<(u64, String)> {
        let changed = self.changed?;
        (now.saturating_duration_since(changed) >= DEBOUNCE).then(|| self.ask())
    }

    /// The search of the text as it is, without the wait (Enter). `None`
    /// for an empty field, and while the answer for this text is awaited
    /// or already here.
    pub fn at_once(&mut self) -> Option<(u64, String)> {
        let text = self.query.trim();
        let answered = self.found.as_ref().is_some_and(|f| f.query == text);
        let awaited = self.searching && self.changed.is_none();
        (!text.is_empty() && !answered && !awaited).then(|| self.ask())
    }

    fn ask(&mut self) -> (u64, String) {
        self.changed = None;
        self.asked += 1;
        self.searching = true;
        self.failure = None;
        (self.asked, self.query.trim().to_string())
    }

    /// The site's answer to the search of number `asked`.
    pub fn arrived(&mut self, asked: u64, result: Result<Vec<SearchHit>, Failure>) {
        if asked != self.asked || !self.searching {
            return;
        }
        self.searching = false;
        match result {
            Ok(hits) => {
                self.found = Some(Found {
                    query: self.query.trim().to_string(),
                    hits,
                })
            }
            Err(failure) => self.failure = Some(failure),
        }
    }

    /// The results for the text as it is now; `None` while there are none
    /// for it yet.
    pub fn current(&self) -> Option<&[SearchHit]> {
        self.found
            .as_ref()
            .filter(|found| found.query == self.query.trim())
            .map(|found| found.hits.as_slice())
    }

    /// The first result for the text as it is now.
    pub fn first(&self) -> Option<&SearchHit> {
        self.current().and_then(|hits| hits.first())
    }
}

pub fn view<'a>(app: &'a App, t: &'static Tokens) -> El<'a> {
    let reading = &app.reading;
    let search = &reading.search;
    let demo = app.model.demo;
    let field = text_input(words::read::SEARCH_FIELD, &search.query)
        .id(FIELD)
        .on_input(|text| Message::Read(Msg::Typed(text)))
        .on_submit(Message::Read(Msg::Submit))
        .size(15)
        .padding([10, 14])
        .width(Fill)
        .style(move |_, status| text_input::Style {
            background: Background::from(t.card),
            border: Border {
                color: if matches!(status, text_input::Status::Focused { .. }) {
                    t.blue
                } else {
                    t.border
                },
                width: 1.0,
                radius: Radius::from(10.0),
            },
            icon: t.faint,
            placeholder: t.faint,
            value: t.strong,
            selection: Color { a: 0.35, ..t.blue },
        });

    // One line under the field says where the search stands.
    let line = if search.query.trim().is_empty() {
        words::read::SEARCH_HINT.to_string()
    } else if search.waiting() || search.searching {
        words::read::SEARCHING.to_string()
    } else if search.failure.is_some() {
        String::new()
    } else {
        match search.current() {
            Some([]) => words::read::search_none(search.query.trim()),
            Some(hits) => words::read::search_count(hits.len(), LIMIT as usize),
            None => String::new(),
        }
    };

    let mut list = column![].spacing(2);
    if let Some(failure) = search.failure {
        list = list.push(failure_note(failure, false, demo, t));
    }
    // While the next answer is awaited, the last one stays.
    if let Some(found) = &search.found {
        for hit in &found.hits {
            let area = reading.area_name(&hit.slug);
            let place = match &hit.subject {
                Some(subject) => format!("{area} · {}", reading.subject_name(subject)),
                None => area,
            };
            list = list.push(page_row(
                &hit.slug,
                &hit.title,
                Some(place),
                hit.summary.as_deref(),
                status_tag(hit.status, hit.reviewed_by.as_deref()),
                t,
            ));
        }
    }

    column![
        inset(column![field].max_width(560)),
        space().height(10),
        inset(text(line).size(12.5).color(t.faint)),
        space().height(10),
        scroll(column![list].max_width(784), t),
    ]
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hit(slug: &str) -> SearchHit {
        SearchHit {
            slug: slug.into(),
            title: slug.into(),
            summary: None,
            subject: None,
            status: None,
            reviewed_by: None,
        }
    }

    #[test]
    fn a_search_is_due_250_ms_after_the_last_letter() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut search = Search::default();
        assert!(search.due(at(0)).is_none());
        search.typed("k".into(), at(0));
        search.typed("ke".into(), at(200));
        assert!(search.waiting());
        assert!(search.due(at(449)).is_none());
        assert_eq!(search.due(at(450)), Some((1, "ke".into())));
        // Asked once.
        assert!(!search.waiting());
        assert!(search.due(at(5000)).is_none());
        assert!(search.at_once().is_none());
        search.arrived(1, Ok(vec![hit("a/b")]));
        assert_eq!(search.first().map(|h| h.slug.as_str()), Some("a/b"));
        assert!(search.at_once().is_none());
    }

    #[test]
    fn an_old_answer_is_dropped_and_a_failure_can_be_asked_again() {
        let now = Instant::now();
        let mut search = Search::default();
        search.typed("one".into(), now);
        let (first, _) = search.at_once().unwrap();
        search.typed("two".into(), now);
        search.arrived(first, Ok(vec![hit("a/one")]));
        assert!(search.found.is_none());
        let (second, query) = search.at_once().unwrap();
        assert_eq!(query, "two");
        // The first answer, late, is still not this search's.
        search.arrived(first, Ok(vec![hit("a/one")]));
        assert!(search.found.is_none() && search.searching);
        search.arrived(second, Err(Failure::Offline));
        assert_eq!(search.failure, Some(Failure::Offline));
        assert!(search.current().is_none());
        // "Try again" asks the same text once more.
        let (third, query) = search.at_once().unwrap();
        assert_eq!((third, query.as_str()), (second + 1, "two"));
        assert_eq!(search.failure, None);
    }

    #[test]
    fn the_field_keeps_a_bounded_text() {
        let mut search = Search::default();
        search.typed("è".repeat(500), Instant::now());
        assert!(search.query.len() <= MAX_QUERY_BYTES);
        assert!(search.query.chars().all(|c| c == 'è'));
    }
}

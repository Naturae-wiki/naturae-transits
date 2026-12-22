//! The Read screens with what the demo world's site answers, for
//! screenshots: no network, the answers are the fixtures of `naturae-wiki`
//! (pages of the wiki, CC BY-SA 4.0; credits in that folder). The one
//! figure those pages show is the demo world's copy of it
//! (tools/e2e/wiki-demo, with its own credits).

use std::time::Instant;

use naturae_wiki::types::{Page, Popular, SearchResults, Status, SubjectOutline, Subjects};
use time::OffsetDateTime;
use time::macros::datetime;

use super::page::{self, Figure};
use super::saved::Kept;
use super::search::Search;
use super::{Failure, Loaded, Place, Reading};

const SUBJECTS: &str = include_str!("../../../naturae-wiki/tests/fixtures/subjects.json");
const POPULAR: &str = include_str!("../../../naturae-wiki/tests/fixtures/popular.json");
const PHYSICS: &str = include_str!("../../../naturae-wiki/tests/fixtures/subject-physics.json");
const KEPLER: &str = include_str!("../../../naturae-wiki/tests/fixtures/search-kepler.json");

/// The pages the reader's pictures show: the name in a state, the site's
/// answer, and a heading in the middle of the page.
const PAGES: [(&str, &str, &str); 4] = [
    (
        "clausius",
        include_str!("../../../naturae-wiki/tests/fixtures/page-clausius-statement.json"),
        "equivalence-with-kelvin-planck",
    ),
    (
        "ideal-gas",
        include_str!("../../../naturae-wiki/tests/fixtures/page-ideal-gas-processes.json"),
        "summary",
    ),
    (
        "kepler",
        include_str!("../../../naturae-wiki/tests/fixtures/page-keplers-laws.json"),
        "law-of-periods-from-newtonian-gravity",
    ),
    (
        "noether",
        include_str!("../../../naturae-wiki/tests/fixtures/pages/noethers-theorem-for-fields.json"),
        "translations-and-phase-rotations",
    ),
];

/// The figures of those pages, by the end of their address.
const FIGURES: [(&str, &[u8]); 1] = [(
    "/figures/thermodynamics/first-law/four-processes.svg",
    include_bytes!(
        "../../../../tools/e2e/wiki-demo/figures/thermodynamics/first-law/four-processes.svg"
    ),
)];

/// The states of the Read screens a screenshot can show.
pub const STATES: [(&str, &str); 18] = [
    ("page-clausius", "Read: a short page, from its top"),
    (
        "page-clausius-middle",
        "Read: the same page at one of its headings",
    ),
    (
        "page-ideal-gas",
        "Read: a page with a figure and a table, from its top",
    ),
    (
        "page-ideal-gas-middle",
        "Read: the same page at one of its headings",
    ),
    ("page-kepler", "Read: a page with formulas, from its top"),
    (
        "page-kepler-middle",
        "Read: the same page at one of its headings",
    ),
    (
        "page-noether",
        "Read: the page with the most formulas, from its top",
    ),
    (
        "page-noether-middle",
        "Read: the same page at one of its headings",
    ),
    ("read-home", "Read: the subjects and the most read pages"),
    ("read-subject", "Read: a subject, its areas and pages"),
    ("read-search", "Read: a search with results"),
    ("read-search-none", "Read: a search that finds nothing"),
    (
        "read-tags",
        "Read: a subject as it would look if the site's lists said each page's status (they do not today)",
    ),
    ("read-loading", "Read: Home before the site answered"),
    ("read-offline", "Read: Home when the site cannot be reached"),
    ("read-saved", "Read: Saved, with two pages"),
    ("read-saved-empty", "Read: Saved, before the first page"),
    (
        "page-saved-offline",
        "Read: a saved page while the site cannot be reached",
    ),
];

fn broken(e: serde_json::Error) -> String {
    format!("a fixture of the wiki: {e}")
}

/// The Read screens in a named state (see [`STATES`]); `None` for a name
/// that is not one of them.
pub fn reading(state: &str) -> Option<Result<Reading, String>> {
    STATES
        .iter()
        .any(|(name, _)| *name == state)
        .then(|| build(state))
}

/// A page of [`PAGES`] in the reader, as if the site had just sent it and
/// its figures; with `middle`, to be scrolled to a heading of it.
fn page_state(reading: &mut Reading, name: &str, now: Instant) -> Result<(), String> {
    let (name, middle) = match name.strip_suffix("-middle") {
        Some(name) => (name, true),
        None => (name, false),
    };
    let (_, json, heading) = PAGES
        .iter()
        .find(|(page, ..)| *page == name)
        .ok_or_else(|| format!("no page '{name}' among the fixtures"))?;
    let fetched: Page = serde_json::from_str(json).map_err(broken)?;
    let id = fetched.id.clone();
    let asked = reading.reader.arrived(
        &id,
        Ok(Some(std::sync::Arc::new(page::prepare(fetched)))),
        now,
    );
    for src in asked {
        let figure = FIGURES
            .iter()
            .find(|(end, _)| src.ends_with(end))
            .and_then(|(_, bytes)| super::figure::check(bytes.to_vec(), page::FIGURE_COLUMN).ok());
        reading
            .reader
            .figures
            .insert(src, figure.map_or(Figure::Missing, Figure::Ready));
    }
    reading.reader.anchor = middle.then(|| heading.to_string());
    reading.history.go(Place::Page(id));
    Ok(())
}

/// Opens a page of [`PAGES`] and keeps it: in the list only, no file is
/// written.
fn keep(
    reading: &mut Reading,
    name: &str,
    at: OffsetDateTime,
    now: Instant,
) -> Result<String, String> {
    page_state(reading, name, now)?;
    let Place::Page(id) = reading.history.current().clone() else {
        return Err(format!("no page '{name}'"));
    };
    let kept = Kept::of(&reading.reader, &id, at).ok_or("the page is not in hand")?;
    drop(reading.saved.keep(kept));
    Ok(id)
}

fn build(state: &str) -> Result<Reading, String> {
    let now = Instant::now();
    let subjects: Subjects = serde_json::from_str(SUBJECTS).map_err(broken)?;
    let popular: Vec<Popular> = serde_json::from_str(POPULAR).map_err(broken)?;
    let mut reading = Reading {
        subjects: Loaded::ready(subjects.subjects, now),
        popular: Loaded::ready(popular, now),
        ..Reading::default()
    };
    reading.saved.listed(Vec::new());
    match state {
        "read-home" => {}
        "read-subject" | "read-tags" => {
            let mut outline: SubjectOutline = serde_json::from_str(PHYSICS).map_err(broken)?;
            if state == "read-tags" {
                // What the demo world's pages are, said in the list as the
                // site does not yet: one in review, one reviewed, the rest
                // AI drafts.
                let pages = outline.areas.iter_mut().flat_map(|area| {
                    area.pages
                        .iter_mut()
                        .chain(area.groups.iter_mut().flat_map(|g| g.pages.iter_mut()))
                });
                for page in pages {
                    (page.status, page.reviewed_by) = match page.id.rsplit('/').next() {
                        Some("ideal-gas-processes") => (Some(Status::InReview), None),
                        Some("clausius-statement") => (
                            Some(Status::Reviewed),
                            Some("A. Reviewer on 2026-12-01".to_string()),
                        ),
                        _ => (Some(Status::AiDraft), None),
                    };
                }
            }
            reading
                .outlines
                .insert("physics".into(), Loaded::ready(Some(outline), now));
            reading.history.go(Place::Subject("physics".into()));
        }
        "read-search" => {
            let found: SearchResults = serde_json::from_str(KEPLER).map_err(broken)?;
            reading.search = Search::answered("kepler", found.results);
            reading.history.go(Place::Search);
        }
        "read-search-none" => {
            reading.search = Search::answered("photosynthesis", Vec::new());
            reading.history.go(Place::Search);
        }
        "read-loading" => {
            reading.subjects = Loaded {
                loading: true,
                ..Loaded::default()
            };
            reading.popular = Loaded {
                loading: true,
                ..Loaded::default()
            };
        }
        "read-offline" => {
            reading.subjects = Loaded {
                failure: Some(Failure::Offline),
                ..Loaded::default()
            };
            reading.popular = Loaded {
                failure: Some(Failure::Offline),
                ..Loaded::default()
            };
        }
        "read-saved" => {
            for (page, at) in [
                ("kepler", datetime!(2026-12-08 18:20 UTC)),
                ("ideal-gas", datetime!(2026-12-09 9:05 UTC)),
            ] {
                keep(&mut reading, page, at, now)?;
            }
            reading.history.go(Place::Saved);
        }
        "read-saved-empty" => reading.history.go(Place::Saved),
        "page-saved-offline" => {
            let id = keep(
                &mut reading,
                "clausius",
                datetime!(2026-12-09 9:05 UTC),
                now,
            )?;
            if let Some(page) = reading.reader.pages.get_mut(&id) {
                page.arrived(Err(Failure::Offline), now);
            }
        }
        other => match other.strip_prefix("page-") {
            Some(name) => page_state(&mut reading, name, now)?,
            None => return Err(format!("no Read state '{other}'")),
        },
    }
    Ok(reading)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_state_builds() {
        for (state, _) in STATES {
            let reading = reading(state).expect(state).expect(state);
            // A picture waits for nothing.
            assert!(
                state == "read-loading" || !reading.busy(),
                "{state} is waiting"
            );
        }
        assert!(reading("searching").is_none());
    }

    #[test]
    fn the_pages_of_the_reader_come_whole_and_offline() {
        for (name, _, heading) in PAGES {
            let top = reading(&format!("page-{name}")).unwrap().unwrap();
            let Place::Page(id) = top.history.current().clone() else {
                panic!("{name} is not on a page");
            };
            let doc = top.reader.doc(&id).expect(name);
            assert!(!doc.refused && !doc.parts.is_empty(), "{name}");
            // The heading of the middle is one of the page's own.
            assert!(doc.page.headings.iter().any(|h| h.id == heading), "{name}");
            assert_eq!(top.reader.anchor, None);
            // Every figure the page shows is in this repository.
            for src in &doc.figures {
                assert!(
                    matches!(top.reader.figures.get(src), Some(Figure::Ready(_))),
                    "{name}: {src}"
                );
            }
            let middle = reading(&format!("page-{name}-middle")).unwrap().unwrap();
            assert_eq!(middle.reader.anchor.as_deref(), Some(heading));
        }
        let figures: usize = PAGES
            .iter()
            .map(|(name, ..)| reading(&format!("page-{name}")).unwrap().unwrap())
            .map(|r| r.reader.figures.len())
            .sum();
        assert_eq!(figures, 1);
    }

    #[test]
    fn the_lists_of_today_carry_no_status() {
        let reading = reading("read-subject").unwrap().unwrap();
        let outline = reading.outlines["physics"].value.clone().unwrap().unwrap();
        let said = outline
            .areas
            .iter()
            .flat_map(|a| a.groups.iter().flat_map(|g| &g.pages))
            .filter(|p| p.status.is_some())
            .count();
        assert_eq!(said, 0);
    }
}

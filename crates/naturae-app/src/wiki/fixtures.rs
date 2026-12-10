//! The Read screens with what the demo world's site answers, for
//! screenshots: no network, the answers are the fixtures of `naturae-wiki`
//! (pages of the wiki, CC BY-SA 4.0; credits in that folder).

use std::time::Instant;

use naturae_wiki::types::{Popular, SearchResults, Status, SubjectOutline, Subjects};

use super::search::Search;
use super::{Failure, Loaded, Place, Reading};

const SUBJECTS: &str = include_str!("../../../naturae-wiki/tests/fixtures/subjects.json");
const POPULAR: &str = include_str!("../../../naturae-wiki/tests/fixtures/popular.json");
const PHYSICS: &str = include_str!("../../../naturae-wiki/tests/fixtures/subject-physics.json");
const KEPLER: &str = include_str!("../../../naturae-wiki/tests/fixtures/search-kepler.json");

/// The states of the Read screens a screenshot can show.
pub const STATES: [(&str, &str); 8] = [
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
    ("read-saved", "Read: Saved, which a later version fills"),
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

fn build(state: &str) -> Result<Reading, String> {
    let now = Instant::now();
    let subjects: Subjects = serde_json::from_str(SUBJECTS).map_err(broken)?;
    let popular: Vec<Popular> = serde_json::from_str(POPULAR).map_err(broken)?;
    let mut reading = Reading {
        subjects: Loaded::ready(subjects.subjects, now),
        popular: Loaded::ready(popular, now),
        ..Reading::default()
    };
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
        "read-saved" => reading.history.go(Place::Saved),
        other => return Err(format!("no Read state '{other}'")),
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

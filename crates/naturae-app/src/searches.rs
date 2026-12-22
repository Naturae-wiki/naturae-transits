//! The searches of `naturae_client::searches` as this app shows them: a
//! name and a sentence for each, and the one place where a finished report
//! is read according to the search it came from.
//!
//! The screens draw stars, light curves and dips, because that is what the
//! one search there is works on. A second search needs its own words here
//! and its own drawing where the screens ask [`tess_report`] for a report:
//! what is not the report of a TESS search is never drawn as one. The steps
//! are in `docs/adding-a-search.md`.

use naturae_client::searches::{self, Search, TESS};
use transit_core::Report;

/// What the app says of one search.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct About {
    pub search: &'static Search,
    /// Its name, in a list.
    pub name: &'static str,
    /// What it looks for and where, in one sentence.
    pub what: &'static str,
}

static ABOUT: [About; 1] = [About {
    search: &TESS,
    name: crate::text::searches::TESS_NAME,
    what: crate::text::searches::TESS_WHAT,
}];

/// What the app says of `search`; `None` for one it has no words for.
pub fn about(search: &Search) -> Option<&'static About> {
    ABOUT.iter().find(|a| a.search == search)
}

/// The searches this app shows, in the order of the list.
pub fn all() -> impl Iterator<Item = &'static About> {
    searches::ALL.iter().filter_map(|s| about(s))
}

/// A finished report of the TESS search, read for display; `None` if it is
/// of another search, or cannot be read.
pub fn tess_report(json: &str) -> Option<Report> {
    let report: Report = serde_json::from_str(json).ok()?;
    (searches::of_family(&report.algorithm) == Some(&TESS)).then_some(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_search_has_its_words() {
        for search in searches::ALL {
            let about = about(search).unwrap_or_else(|| panic!("no words for {search:?}"));
            assert!(!about.name.is_empty() && about.what.ends_with('.'));
        }
        assert_eq!(all().count(), searches::ALL.len());
    }
}

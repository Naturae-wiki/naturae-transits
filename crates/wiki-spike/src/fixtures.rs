//! Three real pages, as the page API of a local copy of the site answered
//! them (content of the wiki's public repository, 2026-12-07); only `url`
//! was changed from the local address to the public one. One page heavy with
//! formulas, one with a figure and a table, one with a numbered list.
//!
//! The pages and the figure are from Naturae, https://naturae.wiki, by the
//! Naturae contributors, under CC BY-SA 4.0
//! (https://creativecommons.org/licenses/by-sa/4.0/). Changed: the `url`
//! field only.

pub const ALL: [(&str, &str); 3] = [
    (
        "keplers-laws",
        include_str!("../fixtures/keplers-laws.json"),
    ),
    (
        "ideal-gas-processes",
        include_str!("../fixtures/ideal-gas-processes.json"),
    ),
    (
        "noethers-theorem-for-fields",
        include_str!("../fixtures/noethers-theorem-for-fields.json"),
    ),
];

/// The figures the fixture pages show, by their path on the site.
pub const FIGURES: [(&str, &[u8]); 1] = [(
    "/figures/thermodynamics/first-law/four-processes.svg",
    include_bytes!("../fixtures/figures/four-processes.svg"),
)];

pub fn figure(src: &str) -> Option<&'static [u8]> {
    FIGURES.iter().find(|(p, _)| *p == src).map(|(_, b)| *b)
}

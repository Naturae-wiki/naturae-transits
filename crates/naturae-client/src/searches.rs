//! The searches this program can do. Today there is one, the search of
//! TESS light curves for transits ([`TESS`]).
//!
//! A search is told apart by the engine its tasks name: `transit-core
//! 0.5.0` is the engine family `transit-core` in one version. So the
//! protocol needs no new field, and a task for an engine nobody here has
//! is refused as before.
//!
//! To add one: write its [`Search`], put it in [`ALL`], and follow what
//! the compiler asks for from there ([`Input`] is matched without a
//! catch-all wherever the loop depends on what a task needs). Two things
//! are outside this file and are listed in `docs/adding-a-search.md`: the
//! site must learn the kind of task, and `ClientInfo` names one engine
//! only.

use transit_core::Params;
use transit_core::analyze::analyze;

/// What the loop fetches before it runs the engine on a task.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// The 2-minute light curves of one star, a file per sector, from the
    /// public TESS bucket.
    TessLightCurves,
}

/// One search: its engine, and what the engine works on.
pub struct Search {
    /// A fixed short name, for files: never shown, never changed.
    pub id: &'static str,
    /// The engine and its version, as tasks and reports name it.
    pub engine: &'static str,
    pub input: Input,
    /// The parameters a task must carry, byte for byte (decision D5).
    pub params: fn() -> String,
    /// The files of one task in, the canonical report out, or why there is
    /// none.
    pub run: fn(&[&[u8]]) -> Result<String, String>,
}

impl std::fmt::Debug for Search {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Search")
            .field("id", &self.id)
            .field("engine", &self.engine)
            .finish_non_exhaustive()
    }
}

impl PartialEq for Search {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

/// Transits of planets, and other dips, in the light curves of TESS.
pub static TESS: Search = Search {
    id: "tess-transits",
    engine: transit_core::ALGORITHM,
    input: Input::TessLightCurves,
    params: || serde_json::to_string(&Params::default()).unwrap_or_default(),
    run: |files| {
        analyze(files, &Params::default())
            .map(|report| report.canonical_json())
            .map_err(|e| e.to_string())
    },
};

/// Every search of this build.
pub static ALL: &[&Search] = &[&TESS];

/// The engine's name without its version.
fn family(engine: &str) -> &str {
    engine.split(' ').next().unwrap_or(engine)
}

/// The search that runs tasks of exactly this engine.
pub fn for_engine(engine: &str) -> Option<&'static Search> {
    ALL.iter().copied().find(|s| s.engine == engine)
}

/// The search an engine belongs to, whatever its version: for a record or
/// a campaign of an older or newer program.
pub fn of_family(engine: &str) -> Option<&'static Search> {
    ALL.iter()
        .copied()
        .find(|s| family(s.engine) == family(engine))
}

/// The search of this id.
pub fn by_id(id: &str) -> Option<&'static Search> {
    ALL.iter().copied().find(|s| s.id == id)
}

/// The engines of this build, as a sentence names them.
pub fn engines() -> String {
    ALL.iter().map(|s| s.engine).collect::<Vec<_>>().join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_search_is_found_by_its_engine() {
        assert_eq!(for_engine(transit_core::ALGORITHM), Some(&TESS));
        // Another version is not run, but it is known whose it is.
        assert_eq!(for_engine("transit-core 9.9.9"), None);
        assert_eq!(of_family("transit-core 9.9.9"), Some(&TESS));
        for other in ["", "transit-cores 0.5.0", "another-engine 1.0.0"] {
            assert_eq!(for_engine(other), None, "{other}");
            assert_eq!(of_family(other), None, "{other}");
        }
        assert_eq!(by_id("tess-transits"), Some(&TESS));
    }

    /// Two searches that shared an id or an engine family would take each
    /// other's tasks and records.
    #[test]
    fn no_two_searches_are_confused() {
        for (i, a) in ALL.iter().enumerate() {
            assert!(!(a.params)().is_empty(), "{a:?}");
            assert_eq!(for_engine(a.engine), Some(*a));
            for b in &ALL[i + 1..] {
                assert_ne!(a.id, b.id);
                assert_ne!(family(a.engine), family(b.engine));
            }
        }
    }
}

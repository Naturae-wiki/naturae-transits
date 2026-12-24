//! Golden pictures of the app's states (plan, Task 13; the wiki plan, W5
//! and W12). Every state is drawn with no window by `shot::render_fixture`
//! in both palettes and compared, pixel for pixel, with the picture kept
//! under `tests/golden` (computing) or `tests/goldens/wiki` (reading).
//!
//! A picture that is not there fails the test: nothing is ever recorded
//! by a plain run. To record or re-record, after a look at the result:
//!
//!   NATURAE_UPDATE_GOLDEN=1 cargo test -p naturae-app --test screens
//!
//! The comparison is exact on the reference platform only, macOS on Apple
//! silicon (plan, D22): the rasteriser's arithmetic may differ elsewhere,
//! where the same tests only check that each picture is drawn.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use naturae_app::shot::{self, Picture};
use naturae_app::style::Mode;

/// The computing states with a picture: the plan's list, by the names of
/// `fixtures::STATES`.
const COMPUTE: [&str; 23] = [
    "not-connected",
    "connect-code",
    "first-star",
    "signals",
    "waiting",
    "waiting-reopened",
    "paused",
    "on-battery",
    "offline",
    "compute-off",
    "update-needed",
    "disconnected",
    "simple",
    "simple-first",
    "simple-paused",
    "my-stars-empty",
    "my-stars",
    "my-star",
    "signals-screen-empty",
    "signals-screen",
    "this-computer",
    "panel-searching",
    "panel-paused",
];

/// The Read screens (W5).
const READ: [&str; 6] = [
    "read-home",
    "read-subject",
    "read-search",
    "read-search-none",
    "read-saved",
    "read-saved-empty",
];

/// The reader: four pages, each from its top and at a heading (W12).
const READER: [&str; 9] = [
    "page-clausius",
    "page-clausius-middle",
    "page-ideal-gas",
    "page-ideal-gas-middle",
    "page-kepler",
    "page-kepler-middle",
    "page-noether",
    "page-noether-middle",
    "page-saved-offline",
];

/// The folders of goldens (`true`: the wiki's) and the states of each.
fn groups() -> Vec<(bool, Vec<&'static str>)> {
    vec![
        (false, COMPUTE.to_vec()),
        (true, [READ.to_vec(), READER.to_vec()].concat()),
    ]
}

const MODES: [(Mode, &str); 2] = [(Mode::Night, "night"), (Mode::Day, "day")];

/// Whether pictures are compared exactly here (D22).
const REFERENCE: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

fn updating() -> bool {
    std::env::var("NATURAE_UPDATE_GOLDEN").is_ok_and(|v| v == "1")
}

fn folder(wiki: bool) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(if wiki {
        "tests/goldens/wiki"
    } else {
        "tests/golden"
    })
}

/// Compares `picture` with the golden at `path`. A golden that is not
/// there is a failure, unless `update` (then it is written, as is one
/// that differs).
fn check(picture: &Picture, path: &Path, update: bool, exact: bool) -> Result<(), String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let kept = match std::fs::read(path) {
        Ok(bytes) => Some(Picture::from_png(&bytes).map_err(|e| format!("{name}: {e}"))?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(format!("{name}: {e}")),
    };
    if kept.as_ref() == Some(picture) {
        return Ok(());
    }
    if update {
        std::fs::create_dir_all(path.parent().expect("a folder")).map_err(|e| e.to_string())?;
        return std::fs::write(path, picture.png()?).map_err(|e| format!("{name}: {e}"));
    }
    let Some(kept) = kept else {
        return Err(format!(
            "{name}: no golden picture (record with NATURAE_UPDATE_GOLDEN=1, after a look)"
        ));
    };
    if !exact {
        // Not the reference platform: drawn, and of the golden's size.
        return if (kept.width, kept.height) == (picture.width, picture.height) {
            Ok(())
        } else {
            Err(format!("{name}: not the golden's size"))
        };
    }
    // What was drawn, beside the test's other files, to look at.
    let drawn = Path::new(env!("CARGO_TARGET_TMPDIR")).join(&*name);
    let _ = std::fs::write(&drawn, picture.png()?);
    let differing = if (kept.width, kept.height) == (picture.width, picture.height) {
        kept.rgba
            .as_chunks::<4>()
            .0
            .iter()
            .zip(picture.rgba.as_chunks::<4>().0.iter())
            .filter(|(a, b)| a != b)
            .count()
            .to_string()
    } else {
        "all".to_string()
    };
    Err(format!(
        "{name}: {differing} pixels differ from the golden; drawn: {}",
        drawn.display()
    ))
}

/// Draws every state of `states` in both palettes and checks each
/// against its golden; every failure is told, not only the first.
#[track_caller]
fn goldens(states: &[&str], wiki: bool) {
    let mut failures = Vec::new();
    for state in states {
        for (mode, palette) in MODES {
            let path = folder(wiki).join(format!("{state}-{palette}.png"));
            let result = shot::render_fixture(state, mode, 1.0)
                .map_err(|e| format!("{state}: {e}"))
                .and_then(|picture| check(&picture, &path, updating(), REFERENCE));
            failures.extend(result.err());
        }
    }
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

#[test]
fn rendering_twice_is_identical() {
    // One of each kind: a chart and the mark, the first run, the panel
    // (clear corners), a list of the wiki, a page with formulas scrolled
    // to a heading, a page with a figure.
    for state in [
        "signals",
        "connect-code",
        "panel-searching",
        "read-subject",
        "page-kepler-middle",
        "page-ideal-gas",
    ] {
        for (mode, palette) in MODES {
            let first = shot::render_fixture(state, mode, 1.0).expect(state);
            let second = shot::render_fixture(state, mode, 1.0).expect(state);
            assert!(
                first == second,
                "{state} in {palette} differs between two renders"
            );
            // And it is a picture: of the right size, not one flat colour.
            let size = shot::size_of(state);
            assert_eq!(
                (first.width, first.height),
                (size.width as u32, size.height as u32)
            );
            let colours: BTreeSet<&[u8; 4]> = first.rgba.as_chunks::<4>().0.iter().collect();
            assert!(colours.len() > 16, "{state} in {palette} is almost empty");
        }
    }
}

#[test]
fn the_palettes_and_the_scale_change_the_picture() {
    let night = shot::render_fixture("paused", Mode::Night, 1.0).unwrap();
    let day = shot::render_fixture("paused", Mode::Day, 1.0).unwrap();
    assert!(night != day);
    assert_eq!(&night.rgba[..3], &[0x0a, 0x16, 0x26], "the night ground");
    assert_eq!(&day.rgba[..3], &[0xf8, 0xf4, 0xec], "the day ground");
    let twice = shot::render_fixture("panel-paused", Mode::Night, 2.0).unwrap();
    let once = shot::render_fixture("panel-paused", Mode::Night, 1.0).unwrap();
    assert_eq!(
        (twice.width, twice.height),
        (once.width * 2, once.height * 2)
    );
    // The panel's corners are clear: the picture keeps its alpha.
    assert_eq!(once.rgba[3], 0);
    assert_eq!(Picture::from_png(&once.png().unwrap()).unwrap(), once);
    assert_eq!(Picture::from_png(&day.png().unwrap()).unwrap(), day);
}

#[test]
fn the_ring_is_drawn_on_its_action_and_moves_nothing() {
    // The keyboard's ring on the fifth action, "My stars" in the side
    // bar: a thin line around that entry, and not a pixel elsewhere.
    let mut app = shot::fixture_app("paused", Mode::Day).unwrap();
    let size = shot::size_of("paused");
    let plain = shot::render(&app, size, 1.0, None).unwrap();
    app.ring = Some(4);
    let ringed = shot::render(&app, size, 1.0, None).unwrap();
    let _ = std::fs::write(
        Path::new(env!("CARGO_TARGET_TMPDIR")).join("ring.png"),
        ringed.png().unwrap(),
    );
    let width = plain.width as usize;
    let changed: Vec<(usize, usize)> = plain
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(ringed.rgba.as_chunks::<4>().0.iter())
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(at, _)| (at % width, at / width))
        .collect();
    assert!(changed.len() > 200, "{} pixels of ring", changed.len());
    // All of it in the side bar, on one entry's height.
    let (top, bottom) = (
        changed.iter().map(|p| p.1).min().unwrap(),
        changed.iter().map(|p| p.1).max().unwrap(),
    );
    assert!(changed.iter().all(|p| p.0 < 249), "outside the side bar");
    assert!(bottom - top < 40, "{top} to {bottom}");
    // The ring is the palette's blue.
    let blue = naturae_app::style::DAY.blue.into_rgba8();
    assert!(ringed.rgba.as_chunks::<4>().0.contains(&blue));
    assert!(!plain.rgba.as_chunks::<4>().0.contains(&blue));
}

#[test]
fn the_ring_is_in_sight_wherever_it_goes() {
    // This computer and a page are higher than the window: every action of
    // theirs, and of the side bar, is scrolled to.
    let blue = naturae_app::style::DAY.blue.into_rgba8();
    for state in ["this-computer", "page-kepler", "read-home"] {
        let mut app = shot::fixture_app(state, Mode::Day).unwrap();
        app.reading.reader.anchor = None;
        let size = shot::size_of(state);
        let ringed = |app: &naturae_app::app::App| {
            let picture = shot::render(app, size, 1.0, None).unwrap();
            let ring = picture.rgba.as_chunks::<4>().0;
            ring.iter().filter(|p| **p == blue).count()
        };
        let none = ringed(&app);
        let actions = naturae_app::keys::count(false);
        assert!(actions > 8, "{state}: {actions}");
        for at in 0..actions {
            app.ring = Some(at);
            let drawn = ringed(&app);
            assert!(drawn > none + 20, "{state}: action {at} is out of sight");
        }
    }
}

#[test]
fn a_missing_or_different_golden_fails() {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("golden-wrapper");
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("state-night.png");
    let picture = Picture {
        width: 2,
        height: 1,
        rgba: vec![1, 2, 3, 255, 4, 5, 6, 255],
    };
    // Not there: refused, and nothing is written.
    let refused = check(&picture, &path, false, true).unwrap_err();
    assert!(refused.contains("no golden picture"), "{refused}");
    assert!(!path.exists());
    // Asked to record: written, and then it matches.
    check(&picture, &path, true, true).unwrap();
    check(&picture, &path, false, true).unwrap();
    // One pixel off: refused, and the golden stays as it was.
    let mut other = picture.clone();
    other.rgba[4] = 5;
    let differs = check(&other, &path, false, true).unwrap_err();
    assert!(differs.contains("1 pixels differ"), "{differs}");
    check(&picture, &path, false, true).unwrap();
    // Off the reference platform only the size is held to.
    check(&other, &path, false, false).unwrap();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn every_golden_is_of_a_state() {
    // No picture left behind by a state that is gone or renamed.
    for (wiki, states) in groups() {
        let wanted: BTreeSet<String> = states
            .iter()
            .flat_map(|state| MODES.map(|(_, palette)| format!("{state}-{palette}.png")))
            .collect();
        let kept: BTreeSet<String> = std::fs::read_dir(folder(wiki))
            .expect("the goldens' folder")
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .filter(|name| name.ends_with(".png"))
            .collect();
        let stray: Vec<_> = kept.difference(&wanted).collect();
        assert!(stray.is_empty(), "goldens of no state: {stray:?}");
    }
}

#[test]
fn golden_screens_of_computing() {
    goldens(&COMPUTE, false);
}

#[test]
fn golden_screens_of_reading() {
    goldens(&READ, true);
}

#[test]
fn golden_pages_of_the_reader() {
    goldens(&READER, true);
}

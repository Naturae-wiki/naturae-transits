//! Formulas: the wiki's macros, the prime that goes with a subscript, the
//! errors, and every formula of the pages kept in `tests/fixtures/`.

use naturae_wiki::blocks;
use naturae_wiki::math::{Formulas, Macros, stack_primes, typeset};
use naturae_wiki::types::Page;

fn built_in() -> Macros {
    Macros::built_in()
}

fn fixture(name: &str) -> String {
    let path = format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// A list of formulas: one JSON string a line.
fn formula_list(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("{l}: {e}")))
        .collect()
}

/// mathra itself, with nothing of ours before it.
fn raw_width(tex: &str) -> f32 {
    let opts = mathra::Options {
        display: false,
        strict: true,
        ..mathra::Options::default()
    };
    let svg = mathra::convert(tex, &opts).unwrap().svg;
    let at = svg.find(" width=\"").unwrap() + 8;
    svg[at..at + svg[at..].find("em\"").unwrap()]
        .parse()
        .unwrap()
}

fn width(tex: &str) -> f32 {
    typeset(tex, false, &built_in()).unwrap().width
}

// ------------------------------------------------------- from the spike

#[test]
fn macros_expand_like_katex() {
    let m = built_in();
    assert_eq!(m.expand(r"\dd x").unwrap(), r"\mathrm{d} x");
    assert_eq!(
        m.expand(r"\vers{n}\cdot\vers r").unwrap(),
        r"\hat{n}\cdot\hat{r}"
    );
    assert_eq!(
        m.expand(r"50\unit{W/(m\,K)}").unwrap(),
        r"50\,\mathrm{W/(m\,K)}"
    );
    assert_eq!(m.expand(r"\ddot x\uI").unwrap(), r"\ddot x\hat{\imath}");
    // A macro inside the argument of another, and a line break left alone.
    assert_eq!(
        m.expand(r"\vers{\uK} \\ \uJ").unwrap(),
        r"\hat{\hat{k}} \\ \hat{\jmath}"
    );
}

#[test]
fn a_formula_has_size_and_depth() {
    let f = typeset(r"\frac{p}{q}", false, &built_in()).unwrap();
    assert!(f.width > 0.3 && f.height > 1.0 && f.depth > 0.2, "{f:?}");
    let svg = String::from_utf8(f.svg).unwrap();
    assert!(svg.starts_with("<svg "), "{}", &svg[..40]);
    // Plain units, 100 to the em; one colour for the app to tint; no
    // metadata to carry around.
    let head = &svg[..svg.find('>').unwrap()];
    assert_eq!((f.width, f.height), (0.664, 1.694));
    assert!(head.contains(r#" width="66.4" height="169.4""#), "{head}");
    assert!(!svg.contains("<metadata>"));
    assert!(svg.contains("currentColor"));
    assert_eq!(f.speech, "p over q");
}

#[test]
fn every_fixture_formula_typesets() {
    let mut all = Formulas::new(built_in());
    let mut asked = 0;
    for name in [
        "page-clausius-statement.json",
        "page-ideal-gas-processes.json",
        "page-keplers-laws.json",
        "pages/noethers-theorem-for-fields.json",
    ] {
        let page: Page = serde_json::from_str(&fixture(name)).unwrap();
        let found = blocks::formulas(&blocks::parse(&page.html).unwrap());
        asked += found.len();
        all.typeset_all(&found);
        for (tex, display) in &found {
            let f = all
                .get(tex, *display)
                .expect("typeset")
                .as_ref()
                .unwrap_or_else(|e| panic!("{name}: {e}"));
            assert!(f.width > 0.0 && f.height > 0.0, "{name}: {tex}");
        }
    }
    assert_eq!(asked, 148);
    assert_eq!(all.failures().count(), 0);
    // Each distinct formula once.
    assert!(all.len() < asked && all.len() > 100, "{}", all.len());
}

#[test]
fn every_demo_world_formula_typesets() {
    let list = formula_list(&fixture("formulas/demo-world.txt"));
    assert_eq!(list.len(), 452);
    let m = built_in();
    for tex in &list {
        for display in [false, true] {
            if let Err(e) = typeset(tex, display, &m) {
                panic!("{e}");
            }
        }
    }
}

// ------------------------------------------------------------ the prime

#[test]
fn prime_after_subscript_is_moved() {
    // The subscript first, the primes above it, in a form mathra stacks.
    for (written, wanted) in [
        (r"v_1'", r"v_1^{\mathord{'}}"),
        (r"v'_1", r"v_1^{\mathord{'}}"),
        (r"v_1''", r"v_1^{\mathord{''}}"),
        (r"x''_{ij}", r"x_{ij}^{\mathord{''}}"),
        (r"v_1^{\prime}", r"v_1^{\mathord{'}}"),
        (r"v_1^\prime", r"v_1^{\mathord{'}}"),
        (r"v^{\prime}_1", r"v_1^{\mathord{'}}"),
        (r"v^\prime_1", r"v_1^{\mathord{'}}"),
        (r"v_1^{\prime\prime}", r"v_1^{\mathord{''}}"),
        (r"x_\alpha '", r"x_\alpha^{\mathord{'}}"),
        (
            r"\vec{v}_1' + \mathbf{r}'_i",
            r"\vec{v}_1^{\mathord{'}} + \mathbf{r}_i^{\mathord{'}}",
        ),
        (
            r"\frac{v_1'}{v_2'}",
            r"\frac{v_1^{\mathord{'}}}{v_2^{\mathord{'}}}",
        ),
        // Inside the subscript too.
        (r"a_{b_1'}", r"a_{b_1^{\mathord{'}}}"),
        (r"a_{b_1'}'", r"a_{b_1^{\mathord{'}}}^{\mathord{'}}"),
    ] {
        assert_eq!(stack_primes(written), wanted, "{written}");
    }
    // Left as written: no subscript, an exponent after the prime (mathra
    // stacks those itself), words, and an exponent that is not a prime.
    for same in [
        r"x'",
        r"f''(x)",
        r"x'^2",
        r"x_1'^2",
        r"x'^2_1",
        r"x'_1^2",
        r"x_1^{2}",
        r"x_1^{\primes}",
        r"x^{\prime 2}_1",
        r"\text{Kepler's}_1",
        r"\text{it's a_b' here} + c",
        r"42'\,58''",
        r"a_b",
        r"x_",
        r"x'",
        r"\'_1",
        r"x\_1'",
    ] {
        assert_eq!(stack_primes(same), same);
    }
}

#[test]
fn a_prime_and_a_subscript_take_the_width_of_the_wider() {
    let m = built_in();
    for (primed, bare) in [
        (r"v_1'", r"v_1"),
        (r"v'_1", r"v_1"),
        (r"v_1^{\prime}", r"v_1"),
        (r"\vec{v}_1'", r"\vec{v}_1"),
    ] {
        let (a, b) = (width(primed), width(bare));
        assert!((a - b).abs() < 0.05, "{primed}: {a} em, {bare}: {b} em");
    }
    // A long subscript and three primes: as wide as the subscript makes it.
    assert!((width(r"x_{n+1}'''") - width(r"x_{n+1}")).abs() < 0.05);
    // Nothing else changes: a prime alone is what mathra makes of it.
    assert_eq!(width(r"f'(x)"), raw_width(r"f'(x)"));
    // What is read aloud is the formula as written.
    assert_eq!(typeset(r"v_1'", false, &m).unwrap().speech, "v sub 1 prime");
}

/// The reason for [`stack_primes`]. When this fails, mathra sets the prime
/// above the subscript by itself: take the rewrite out of `math.rs`, look
/// at the pictures again and record the goldens anew.
#[test]
fn mathra_still_sets_a_prime_beside_its_subscript() {
    let (side_by_side, bare) = (raw_width(r"v_1'"), raw_width(r"v_1"));
    assert!(
        side_by_side > bare + 0.25,
        "v_1' is {side_by_side} em and v_1 is {bare} em: mathra stacks them now"
    );
}

// ----------------------------------------------------------- the errors

#[test]
fn error_returns_the_tex() {
    let m = built_in();
    for bad in [r"\frac{a}{", r"\nosuchcommand{x} + 1", r"a \right)", r"x^"] {
        let e = typeset(bad, false, &m).unwrap_err();
        assert_eq!(e.tex, bad, "the source as the page wrote it");
        assert!(!e.reason.is_empty());
    }
    // The source of the error is the page's, macros unexpanded.
    let e = typeset(r"\dd x \nosuchcommand", true, &m).unwrap_err();
    assert_eq!(e.tex, r"\dd x \nosuchcommand");

    let mut all = Formulas::new(m);
    all.typeset_all(&[
        (r"\frac{a}{".into(), false),
        ("x".into(), false),
        (r"\frac{a}{".into(), false),
    ]);
    assert_eq!(all.len(), 2);
    assert!(all.get("x", false).unwrap().is_ok());
    assert!(all.get("x", true).is_none(), "never asked for");
    let failed: Vec<&str> = all.failures().map(|f| f.tex.as_str()).collect();
    assert_eq!(failed, [r"\frac{a}{"]);
}

#[test]
fn macros_that_never_end_are_an_error_not_a_hang() {
    let m = Macros::from_katex_json(r#"{"\\a": "\\b\\b", "\\b": "\\a\\a"}"#).unwrap();
    let e = typeset(r"\a", false, &m).unwrap_err();
    assert_eq!(e.tex, r"\a");
}

// ----------------------------------------------------------- the macros

#[test]
fn site_macros_win() {
    // The site's own file is the built-in list.
    let site = fixture("../../../../tools/e2e/wiki-demo/katex-macros.json");
    assert_eq!(Macros::from_katex_json(&site).unwrap(), built_in());

    // A list from the site replaces the built-in one whole.
    let json =
        r#"{"\\dd": "\\partial", "\\RR": "\\mathbb{R}", "\\pair": "\\langle #1, #2 \\rangle"}"#;
    let m = Macros::site_or_built_in(Some(json));
    assert_eq!(
        m.expand(r"\dd x \in \RR").unwrap(),
        r"\partial x \in \mathbb{R}"
    );
    assert_eq!(
        m.expand(r"\pair{a}{\dd b}").unwrap(),
        r"\langle a, \partial b \rangle"
    );
    assert_eq!(
        m.expand(r"\unit{m}").unwrap(),
        r"\unit{m}",
        "not the site's"
    );
    assert!(typeset(r"x \in \RR", false, &m).is_ok());
    assert!(typeset(r"x \in \RR", false, &built_in()).is_err());

    // No list, or nothing usable in it: the built-in six.
    for none in [
        None,
        Some(""),
        Some("{}"),
        Some("[]"),
        Some(r#"{"\\x": 3}"#),
        Some("<html>"),
    ] {
        assert_eq!(Macros::site_or_built_in(none), built_in(), "{none:?}");
    }
}

// ----------------------------------------------------------- the census

/// Every distinct formula of the wiki, typeset inline and as a display
/// formula. Run by hand before a mathra update:
///
/// `NATURAE_FORMULA_CENSUS=/path/to/list cargo test -p naturae-wiki --test math -- --ignored`
///
/// The list is one JSON string a line (the form of
/// `tests/fixtures/formulas/demo-world.txt`), made from the annotations of
/// every page of a copy of the site on this computer. It is not kept in
/// this repository.
#[test]
#[ignore = "needs the list of the wiki's formulas, named by NATURAE_FORMULA_CENSUS"]
fn all_census_formulas_typeset() {
    let path = std::env::var("NATURAE_FORMULA_CENSUS")
        .expect("NATURAE_FORMULA_CENSUS names the list of formulas");
    let list = formula_list(&std::fs::read_to_string(&path).unwrap());
    assert!(list.len() > 1000, "{}: only {} formulas", path, list.len());
    let m = built_in();
    let mut failed = Vec::new();
    let mut moved = 0;
    for tex in &list {
        let expanded = m.expand(tex).unwrap_or_default();
        if stack_primes(&expanded) != expanded {
            moved += 1;
        }
        for display in [false, true] {
            if let Err(e) = typeset(tex, display, &m) {
                failed.push(e.to_string());
            }
        }
    }
    println!(
        "{} formulas, {moved} with a prime moved over its subscript, {} failures",
        list.len(),
        failed.len()
    );
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

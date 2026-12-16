//! Formulas: the wiki's macros, the primes written as exponents, the
//! errors, and every formula of the pages kept in `tests/fixtures/`.

use naturae_wiki::blocks;
use naturae_wiki::math::{Formulas, Macros, raise_primes, typeset};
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
fn raw(tex: &str, display: bool) -> Result<String, String> {
    let opts = mathra::Options {
        display,
        strict: true,
        ..mathra::Options::default()
    };
    mathra::convert(tex, &opts)
        .map(|o| o.svg)
        .map_err(|e| e.to_string())
}

/// A size in em from the head of mathra's SVG: what follows `key`.
fn raw_size(tex: &str, key: &str) -> f32 {
    let svg = raw(tex, false).unwrap();
    let at = svg.find(key).unwrap() + key.len();
    svg[at..at + svg[at..].find("em\"").unwrap()]
        .trim()
        .parse()
        .unwrap()
}

fn raw_width(tex: &str) -> f32 {
    raw_size(tex, " width=\"")
}

fn raw_height(tex: &str) -> f32 {
    raw_size(tex, " height=\"")
}

fn raw_depth(tex: &str) -> f32 {
    -raw_size(tex, "vertical-align:")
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
fn every_prime_becomes_an_exponent() {
    for (written, wanted) in [
        // Alone.
        (r"x'", r"x^{\mathord{'}}"),
        (r"f''(x)", r"f^{\mathord{''}}(x)"),
        (r"x^{\prime}", r"x^{\mathord{'}}"),
        (r"x^\prime", r"x^{\mathord{'}}"),
        (r"x^{\prime\prime}", r"x^{\mathord{''}}"),
        (
            r"(a+b)' + [a,b]'",
            r"(a+b)^{\mathord{'}} + [a,b]^{\mathord{'}}",
        ),
        (r"\mathbf{r}'", r"\mathbf{r}^{\mathord{'}}"),
        (r"\vec r\,'", r"\vec r\,^{\mathord{'}}"),
        (
            r"\left(\frac{f}{g}\right)'",
            r"\left(\frac{f}{g}\right)^{\mathord{'}}",
        ),
        // In small sizes.
        (r"e^{x'}", r"e^{x^{\mathord{'}}}"),
        (r"a_{n'}", r"a_{n^{\mathord{'}}}"),
        (r"\frac{a}{v'}", r"\frac{a}{v^{\mathord{'}}}"),
        // With a subscript: the subscript first, the primes above it.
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
        (r"T'_\mathrm{c}", r"T_\mathrm{c}^{\mathord{'}}"),
        (r"U_\text{eff}''", r"U_\text{eff}^{\mathord{''}}"),
        (r"\mathbf{r}'_i", r"\mathbf{r}_i^{\mathord{'}}"),
        (
            r"\frac{v_1'}{v_2'}",
            r"\frac{v_1^{\mathord{'}}}{v_2^{\mathord{'}}}",
        ),
        (r"a_{b_1'}", r"a_{b_1^{\mathord{'}}}"),
        (r"a_{b_1'}'", r"a_{b_1^{\mathord{'}}}^{\mathord{'}}"),
        // With an exponent: the primes and the exponent in one.
        (r"x'^2", r"x^{\mathord{'}2}"),
        (r"x''^{n+1}", r"x^{\mathord{''}{n+1}}"),
        (r"x'^\mu", r"x^{\mathord{'}\mu}"),
        (r"x_1'^2", r"x_1^{\mathord{'}2}"),
        (r"x'^2_1", r"x_1^{\mathord{'}2}"),
        (r"x'_1^2", r"x_1^{\mathord{'}2}"),
        (r"x^{\prime 2}", r"x^{\mathord{'}2}"),
        (r"x^{\prime 2}_1", r"x_1^{\mathord{'}2}"),
        (r"e^{-x'^2}", r"e^{-x^{\mathord{'}2}}"),
        // After an accent: on an empty base, beside the letter.
        (r"\vec{v}'", r"\vec{v}{}^{\mathord{'}}"),
        (
            r"\vec v' + \hat x''",
            r"\vec v{}^{\mathord{'}} + \hat x{}^{\mathord{''}}",
        ),
        (r"\vec{v}_1'", r"\vec{v}{}_1^{\mathord{'}}"),
        (r"\dot{q}'_k", r"\dot{q}{}_k^{\mathord{'}}"),
        (r"\vec p_i'^2", r"\vec p{}_i^{\mathord{'}2}"),
        (
            r"\overline{z'}'",
            r"\overline{z^{\mathord{'}}}{}^{\mathord{'}}",
        ),
        (r"\vec v x'", r"\vec v x^{\mathord{'}}"),
        // After a digit: a mark, on an empty base.
        (r"42'\,58''", r"42{}^{\mathord{'}}\,58{}^{\mathord{''}}"),
        (r"T_{2'}", r"T_{2{}^{\mathord{'}}}"),
        (r"x\_1'", r"x\_1{}^{\mathord{'}}"),
        // Words are kept, the math beside them is not.
        (
            r"\text{Kepler's} + x'",
            r"\text{Kepler's} + x^{\mathord{'}}",
        ),
        (r"x_\text{it's}'", r"x_\text{it's}^{\mathord{'}}"),
    ] {
        assert_eq!(raise_primes(written), wanted, "{written}");
    }
    // Left as written: no prime, words, an order of scripts TeX refuses, a
    // \prime that is not at the start of its exponent, scripts of nothing.
    for same in [
        r"x_1^{2}",
        r"x^2_1",
        r"\vec{v}_1^2",
        r"\hat{x}",
        r"x_1^{\primes}",
        r"\text{Kepler's}_1",
        r"\text{it's a_b' here} + c",
        r"\tag{1'}",
        r"x^2'",
        r"x^2_1'",
        r"x^{2\prime}",
        r"v^{\,*\prime}",
        r"a_b",
        r"x_",
        r"x^",
        r"\'_1",
        r"a \prime b",
    ] {
        assert_eq!(raise_primes(same), same);
    }
    // Scripts inside scripts without end: an answer, not a crash.
    let deep = "x_{".repeat(5000) + "y'" + &"}".repeat(5000);
    let raised = raise_primes(&deep);
    assert!(raised.starts_with("x_{x_{") && raised.len() == deep.len());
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
    // What is read aloud is the formula as written.
    assert_eq!(typeset(r"v_1'", false, &m).unwrap().speech, "v sub 1 prime");
}

#[test]
fn a_prime_is_at_the_height_of_an_exponent() {
    let m = built_in();
    // How far a formula goes above the baseline.
    let above = |tex: &str| {
        let f = typeset(tex, false, &m).unwrap();
        f.height - f.depth
    };
    // In a line of text a prime stays where mathra's own was, to a
    // fortieth of an em: after a letter, a bracket, and a digit (an arc
    // minute is a mark, not an exponent on top of the digit).
    for tex in [r"x'", r"f'(x)", r"(a+b)'", r"42'\,58''"] {
        let dw = width(tex) - raw_width(tex);
        let dh = above(tex) - raw_height(tex) + raw_depth(tex);
        assert!(dw.abs() < 0.03 && dh.abs() < 0.03, "{tex}: {dw} {dh}");
    }
    // In an exponent the prime goes up with it, and before an exponent it
    // is level with it.
    assert!(above(r"e^{x'}") > raw_height(r"e^{x'}") - raw_depth(r"e^{x'}") + 0.15);
    assert!(above(r"x'^2") < raw_height(r"x'^2") - raw_depth(r"x'^2") - 0.08);
    // After an accent it is beside the letter, with a subscript or without:
    // nothing goes higher than the arrow.
    for tex in [r"\vec{v}'", r"\vec{v}_1'"] {
        assert!((above(tex) - above(r"\vec{v}")).abs() < 0.001, "{tex}");
    }
    // What is read aloud is the formula as written.
    for (tex, said) in [
        (r"x'", "x prime"),
        (r"e^{x'}", "e to the x prime"),
        (r"42'", "42 prime"),
    ] {
        assert_eq!(typeset(tex, false, &m).unwrap().speech, said);
    }
}

/// The first reason for [`raise_primes`]. When this fails, mathra sets the
/// prime above the subscript by itself.
#[test]
fn mathra_still_sets_a_prime_beside_its_subscript() {
    let (side_by_side, bare) = (raw_width(r"v_1'"), raw_width(r"v_1"));
    assert!(
        side_by_side > bare + 0.25,
        "v_1' is {side_by_side} em and v_1 is {bare} em: mathra stacks them now"
    );
}

/// The second reason for [`raise_primes`]. When this fails, mathra raises a
/// prime in an exponent, or sets it level with the exponent after it. When
/// both this and the test above fail, take the rewrite out of `math.rs`,
/// look at the pictures of `docs/design/wiki-reader` again and record the
/// goldens anew; when one fails, look at the pictures and narrow it.
#[test]
fn mathra_still_sets_a_prime_low_in_small_sizes() {
    let (low, raised) = (raw_height(r"e^{x'}"), raw_height(r"e^{x^{\mathord{'}}}"));
    assert!(
        low < raised - 0.15,
        "e^{{x'}} is {low} em high, with the prime as an exponent {raised} em: mathra raises it now"
    );
    let (apart, level) = (raw_height(r"x'^2"), raw_height(r"x^{\mathord{'}2}"));
    assert!(
        apart > level + 0.08,
        "x'^2 is {apart} em high, with the prime in the exponent {level} em: mathra sets them level now"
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
    let mut raised = 0;
    for tex in &list {
        let expanded = m.expand(tex).unwrap_or_default();
        let rewritten = raise_primes(&expanded);
        for display in [false, true] {
            if let Err(e) = typeset(tex, display, &m) {
                failed.push(e.to_string());
            }
            // What mathra sets as written, it sets with the primes raised:
            // `typeset` would fall back to the formula as written, unseen.
            if rewritten != expanded
                && raw(&expanded, display).is_ok()
                && let Err(e) = raw(&rewritten, display)
            {
                failed.push(format!("with the primes raised, {e}: {rewritten}"));
            }
        }
        if rewritten != expanded {
            raised += 1;
        }
    }
    println!(
        "{} formulas, {raised} with primes written as exponents, {} failures",
        list.len(),
        failed.len()
    );
    assert!(failed.is_empty(), "{}", failed.join("\n"));
}

/// How long typesetting takes: every census formula inline and as a display
/// formula, and the formulas of each fixture page. Run by hand, optimised:
///
/// `NATURAE_FORMULA_CENSUS=/path/to/list cargo test --release -p naturae-wiki --test math -- --ignored --nocapture how_long`
#[test]
#[ignore = "a measurement; needs the list named by NATURAE_FORMULA_CENSUS"]
fn how_long_typesetting_takes() {
    use std::time::{Duration, Instant};
    let path = std::env::var("NATURAE_FORMULA_CENSUS")
        .expect("NATURAE_FORMULA_CENSUS names the list of formulas");
    let list = formula_list(&std::fs::read_to_string(&path).unwrap());
    let m = built_in();
    // Once unmeasured: the font is read on the first formula.
    typeset("x", false, &m).unwrap();
    let mut each: Vec<Duration> = Vec::with_capacity(list.len() * 2);
    let mut primed = Duration::ZERO;
    for tex in &list {
        for display in [false, true] {
            let start = Instant::now();
            let done = typeset(tex, display, &m);
            let took = start.elapsed();
            assert!(done.is_ok());
            each.push(took);
            if tex.contains('\'') || tex.contains("\\prime") {
                primed += took;
            }
        }
    }
    let total: Duration = each.iter().sum();
    each.sort();
    println!(
        "census: {} settings in {total:.1?} (those with a prime {primed:.1?}), median {:.1?}, p99 {:.1?}, slowest {:.1?}",
        each.len(),
        each[each.len() / 2],
        each[each.len() * 99 / 100],
        each[each.len() - 1],
    );
    for name in [
        "page-clausius-statement.json",
        "page-ideal-gas-processes.json",
        "page-keplers-laws.json",
        "pages/noethers-theorem-for-fields.json",
    ] {
        let page: Page = serde_json::from_str(&fixture(name)).unwrap();
        let found = blocks::formulas(&blocks::parse(&page.html).unwrap());
        let mut best = Duration::MAX;
        let mut distinct = 0;
        for _ in 0..20 {
            let mut all = Formulas::new(built_in());
            let start = Instant::now();
            all.typeset_all(&found);
            best = best.min(start.elapsed());
            distinct = all.len();
        }
        println!(
            "{name}: {} formulas, {distinct} distinct, {best:.1?} (best of 20)",
            found.len()
        );
    }
}

/// The cap on a formula's length holds for every formula: with no
/// backslash at all, with one only at its start, and for the plain text
/// after the last macro.
#[test]
fn a_formula_too_long_is_refused_with_or_without_a_backslash() {
    use naturae_wiki::math::MAX_EXPANDED_BYTES;
    let macros = Macros::built_in();
    let long = "x+".repeat(MAX_EXPANDED_BYTES / 2 + 1);
    for tex in [
        long.clone(),
        format!("\\alpha {long}"),
        format!("{long}\\alpha"),
        format!("\\alpha {}", "x".repeat(MAX_EXPANDED_BYTES - 4)),
    ] {
        let failed = typeset(&tex, false, &macros).unwrap_err();
        assert!(failed.reason.contains("too long"), "{}", failed.reason);
        assert!(macros.expand(&tex).is_err());
    }
    // Exactly at the cap, a formula is still read.
    let most = "x".repeat(MAX_EXPANDED_BYTES);
    assert_eq!(macros.expand(&most).unwrap().len(), MAX_EXPANDED_BYTES);
    assert!(typeset("x+y", false, &macros).is_ok());
}

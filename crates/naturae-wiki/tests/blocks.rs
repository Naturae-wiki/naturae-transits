//! The page API's HTML to blocks: each kind of block and run the site can
//! send, in hand-written HTML of the shape pulldown-cmark writes, and the
//! real pages of `tests/fixtures/` (see the CREDITS.txt files there).

use naturae_wiki::blocks::{
    Block, Inline, MAX_DEPTH, MAX_HTML_BYTES, Refused, Script, Style, formulas, parse,
};
use naturae_wiki::types::Page;

/// A KaTeX span as the site sends it, cut short: the TeX is in the annotation.
const KATEX: &str = r#"<span class="katex"><span class="katex-mathml"><math><semantics><mrow><mi>p</mi></mrow><annotation encoding="application/x-tex">p &lt; q</annotation></semantics></math></span><span class="katex-html" aria-hidden="true"><span class="base">p</span></span></span>"#;

fn blocks(html: &str) -> Vec<Block> {
    parse(html).expect("small enough")
}

fn plain(text: &str) -> Inline {
    Inline::Text {
        text: text.into(),
        style: Style::default(),
    }
}

/// The runs of the only block, which must be a paragraph.
fn runs(html: &str) -> Vec<Inline> {
    match blocks(html).as_slice() {
        [Block::Paragraph(v)] => v.clone(),
        other => panic!("not one paragraph: {other:?}"),
    }
}

// ------------------------------------------------------- from the spike

#[test]
fn inline_formula_keeps_its_tex_and_the_text_around_it() {
    let html = format!("<p>The {KATEX}–V diagram</p>");
    assert_eq!(
        blocks(&html),
        vec![Block::Paragraph(vec![
            plain("The "),
            Inline::Math {
                tex: "p < q".into()
            },
            plain("–V diagram"),
        ])]
    );
}

#[test]
fn display_formula_splits_the_paragraph() {
    let html = format!(r#"<p>so<span class="katex-display">{KATEX}</span>and</p>"#);
    assert_eq!(
        blocks(&html),
        vec![
            Block::Paragraph(vec![plain("so")]),
            Block::DisplayMath("p < q".into()),
            Block::Paragraph(vec![plain("and")]),
        ]
    );
}

#[test]
fn headings_lists_links_figures_tables() {
    let html = r#"<h2 id="statement">Statement</h2>
<ol>
<li><strong>First</strong> law, see <a href="/mechanics/orbits">orbits</a>.</li>
<li>Second</li>
</ol>
<figure><img src="/figures/a.svg" alt="A curve" loading="lazy"><figcaption>A curve</figcaption></figure>
<table><thead><tr><th>Process</th><th>W</th></tr></thead><tbody>
<tr><td>Isobaric</td><td>p dV</td></tr></tbody></table>"#;
    let b = blocks(html);
    assert_eq!(b.len(), 4, "{b:?}");
    assert_eq!(
        b[0],
        Block::Heading {
            level: 2,
            id: "statement".into(),
            inlines: vec![plain("Statement")],
        }
    );
    let Block::List {
        ordered: true,
        start: 1,
        items,
    } = &b[1]
    else {
        panic!("{:?}", b[1])
    };
    assert_eq!(items.len(), 2);
    let [Block::Paragraph(first)] = items[0].as_slice() else {
        panic!("{:?}", items[0])
    };
    assert!(matches!(&first[0], Inline::Text { text, style } if text == "First" && style.bold));
    assert!(first.iter().any(|i| matches!(i, Inline::Text { text, style }
        if text == "orbits" && style.link.as_deref() == Some("/mechanics/orbits") && !style.missing)));
    assert_eq!(
        b[2],
        Block::Figure {
            src: "/figures/a.svg".into(),
            alt: "A curve".into(),
            caption: vec![plain("A curve")],
        }
    );
    assert_eq!(
        b[3],
        Block::Table {
            head: vec![vec![plain("Process")], vec![plain("W")]],
            rows: vec![vec![vec![plain("Isobaric")], vec![plain("p dV")]]],
        }
    );
}

#[test]
fn a_list_keeps_its_first_number_and_its_inner_list() {
    let html =
        "<ol start=\"3\">\n<li>\n<p>Loose item</p>\n<ul>\n<li>inner</li>\n</ul>\n</li>\n</ol>";
    assert_eq!(
        blocks(html),
        vec![Block::List {
            ordered: true,
            start: 3,
            items: vec![vec![
                Block::Paragraph(vec![plain("Loose item")]),
                Block::List {
                    ordered: false,
                    start: 1,
                    items: vec![vec![Block::Paragraph(vec![plain("inner")])]],
                },
            ]],
        }]
    );
}

// ------------------------------------------------------------ additions

#[test]
fn a_footnote_has_a_reference_and_a_definition() {
    // pulldown-cmark's shape for `Water[^w].` and `[^w]: Boils at **100**.`
    let html = r##"<p>Water<sup class="footnote-reference"><a href="#w">1</a></sup>.</p>
<div class="footnote-definition" id="w"><sup class="footnote-definition-label">1</sup>
<p>Boils at <strong>100</strong>.</p>
</div>"##;
    let b = blocks(html);
    assert_eq!(
        b[0],
        Block::Paragraph(vec![
            plain("Water"),
            Inline::NoteRef {
                id: "w".into(),
                label: "1".into(),
            },
            plain("."),
        ])
    );
    let Block::Note { id, label, blocks } = &b[1] else {
        panic!("{:?}", b[1])
    };
    assert_eq!((id.as_str(), label.as_str()), ("w", "1"));
    let [Block::Paragraph(text)] = blocks.as_slice() else {
        panic!("{blocks:?}")
    };
    assert_eq!(text[0], plain("Boils at "));
    assert!(matches!(&text[1], Inline::Text { text, style } if text == "100" && style.bold));
    assert_eq!(b.len(), 2);
}

#[test]
fn a_code_block_keeps_its_lines_and_names_its_language() {
    let html = "<pre><code class=\"language-rust\">fn main() {\n    let a = 1 &lt; 2;\n}\n</code></pre>\n<pre><code>plain\n</code></pre>";
    assert_eq!(
        blocks(html),
        vec![
            Block::Code {
                lang: Some("rust".into()),
                text: "fn main() {\n    let a = 1 < 2;\n}".into(),
            },
            Block::Code {
                lang: None,
                text: "plain".into(),
            },
        ]
    );
}

#[test]
fn a_rule_is_a_block() {
    assert_eq!(
        blocks("<p>a</p>\n<hr />\n<p>b</p>"),
        vec![
            Block::Paragraph(vec![plain("a")]),
            Block::Rule,
            Block::Paragraph(vec![plain("b")]),
        ]
    );
}

#[test]
fn struck_raised_and_lowered_text() {
    let v =
        runs("<p><del>old</del> H<sub>2</sub>O, 10<sup>3</sup> and <code>x</code> <em>it</em></p>");
    let style_of = |word: &str| -> Style {
        v.iter()
            .find_map(|i| match i {
                Inline::Text { text, style } if text.trim() == word => Some(style.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{word} not in {v:?}"))
    };
    assert!(style_of("old").struck);
    assert_eq!(style_of("2").script, Script::Sub);
    assert_eq!(style_of("3").script, Script::Sup);
    assert_eq!(style_of("H").script, Script::None);
    assert!(style_of("x").code);
    assert!(style_of("it").italic);
}

#[test]
fn an_image_inside_a_paragraph_is_kept_as_an_image() {
    assert_eq!(
        runs(r#"<p>See <img src="/figures/b.svg" alt="A &amp; B"> here.</p>"#),
        vec![
            plain("See "),
            Inline::Image {
                src: "/figures/b.svg".into(),
                alt: "A & B".into(),
            },
            plain(" here."),
        ]
    );
}

#[test]
fn a_link_to_an_unwritten_page_is_marked() {
    let v = runs(
        r##"<p><a class="missing" href="https://example.org/new?filename=orbits.md">orbits</a> and <a href="#top">top</a></p>"##,
    );
    assert!(matches!(&v[0], Inline::Text { text, style }
        if text == "orbits" && style.missing && style.link.is_some()));
    assert!(matches!(&v[2], Inline::Text { text, style }
        if text == "top" && !style.missing && style.link.as_deref() == Some("#top")));
}

#[test]
fn entities_are_decoded_in_text_and_in_attributes() {
    let v = runs(
        r#"<p>p &lt; q &amp; r&nbsp;s &#8211; &#x3c0; <a href="/search?q=a&amp;limit=2">&quot;go&quot;</a></p>"#,
    );
    assert_eq!(v[0], plain("p < q & r\u{a0}s \u{2013} \u{3c0} "));
    assert!(matches!(&v[1], Inline::Text { text, style }
        if text == "\"go\"" && style.link.as_deref() == Some("/search?q=a&limit=2")));
}

#[test]
fn a_line_break_is_kept() {
    assert_eq!(
        runs("<p>one<br />\ntwo</p>"),
        vec![plain("one"), Inline::Break, plain("two")]
    );
}

#[test]
fn unknown_blocks_are_named_not_dropped() {
    let b = blocks(
        "<p>a</p><details><summary>x</summary>hidden</details><aside>y</aside><div class=\"admonition\"><p>z</p></div><p>b</p>",
    );
    assert_eq!(
        b,
        vec![
            Block::Paragraph(vec![plain("a")]),
            Block::Unknown("details".into()),
            Block::Unknown("aside".into()),
            Block::Unknown("div.admonition".into()),
            Block::Paragraph(vec![plain("b")]),
        ]
    );
}

#[test]
fn unknown_things_inside_text_are_named_and_scripts_are_never_text() {
    let v = runs("<p>a <kbd>Ctrl</kbd> <video src=\"v.mp4\">no video</video> b</p>");
    // A harmless phrase tag keeps its words; anything else is named.
    assert_eq!(
        v,
        vec![
            plain("a Ctrl "),
            Inline::Unknown("video".into()),
            plain(" b"),
        ]
    );
    let b = blocks("<script>alert(1)</script><style>p{}</style><p>t</p>");
    assert_eq!(
        b,
        vec![
            Block::Unknown("script".into()),
            Block::Unknown("style".into()),
            Block::Paragraph(vec![plain("t")]),
        ]
    );
    // A task list's box, which stands where a block may: named as a block.
    let b = blocks("<ul><li><input disabled=\"\" type=\"checkbox\"/> do</li></ul>");
    let Block::List { items, .. } = &b[0] else {
        panic!("{b:?}")
    };
    assert_eq!(
        items[0],
        vec![
            Block::Unknown("input".into()),
            Block::Paragraph(vec![plain("do")]),
        ]
    );
}

#[test]
fn a_formula_without_its_tex_is_named_not_blank() {
    let v = runs(r#"<p>a <span class="katex"><span class="katex-html">p</span></span> b</p>"#);
    assert_eq!(
        v,
        vec![plain("a "), Inline::Unknown("katex".into()), plain(" b")]
    );
    let b = blocks(r#"<p><span class="katex-display"><span class="katex">p</span></span></p>"#);
    assert_eq!(b, vec![Block::Unknown("katex-display".into())]);
}

#[test]
fn a_formula_the_site_could_not_typeset_shows_its_source() {
    let v = runs(r#"<p><span class="katex-error" title="ParseError">\frac{a</span></p>"#);
    assert!(matches!(&v[0], Inline::Text { text, style } if text == r"\frac{a" && style.code));
}

#[test]
fn a_page_over_two_megabytes_is_refused() {
    assert_eq!(MAX_HTML_BYTES, 2 * 1024 * 1024);
    let mut html = String::from("<p>");
    html.push_str(&"word ".repeat(MAX_HTML_BYTES / 5));
    html.push_str("</p>");
    assert_eq!(parse(&html), Err(Refused::TooLarge { bytes: html.len() }));
    let fits = format!("<p>{}</p>", "a".repeat(MAX_HTML_BYTES - 7));
    assert_eq!(fits.len(), MAX_HTML_BYTES);
    assert!(parse(&fits).is_ok());
}

#[test]
fn a_page_nested_too_deep_is_refused() {
    let deep = "<blockquote>".repeat(MAX_DEPTH + 1);
    assert_eq!(parse(&deep), Err(Refused::TooDeep));
    let fine = format!(
        "{}<p>x</p>{}",
        "<blockquote>".repeat(8),
        "</blockquote>".repeat(8)
    );
    assert!(parse(&fine).is_ok());
}

#[test]
fn formulas_are_listed_in_order_from_every_kind_of_block() {
    let html = format!(
        r#"<h2 id="a">{KATEX}</h2><ul><li>{KATEX}</li></ul><blockquote><p>{KATEX}</p></blockquote>
<p><span class="katex-display">{KATEX}</span></p>
<figure><img src="/f.svg" alt=""><figcaption>{KATEX}</figcaption></figure>
<table><thead><tr><th>{KATEX}</th></tr></thead><tbody><tr><td>{KATEX}</td></tr></tbody></table>
<div class="footnote-definition" id="n"><sup class="footnote-definition-label">1</sup><p>{KATEX}</p></div>"#
    );
    let f = formulas(&blocks(&html));
    assert_eq!(f.len(), 8);
    assert_eq!(f.iter().filter(|(_, display)| *display).count(), 1);
    assert!(f.iter().all(|(tex, _)| tex == "p < q"));
    assert!(f[3].1, "the display formula is the fourth");
}

// ------------------------------------------------------- the real pages

/// Every page kept in `tests/fixtures/`: three of the demo world and the
/// formula-heavy one of `pages/`.
fn fixture_pages() -> Vec<(String, Page)> {
    let root = format!("{}/tests/fixtures", env!("CARGO_MANIFEST_DIR"));
    let mut out = Vec::new();
    for dir in [root.clone(), format!("{root}/pages")] {
        let mut names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .filter(|n| n.ends_with(".json") && (dir != root || n.starts_with("page-")))
            .collect();
        names.sort();
        for name in names {
            let text = std::fs::read_to_string(format!("{dir}/{name}")).unwrap();
            out.push((name, serde_json::from_str(&text).unwrap()));
        }
    }
    out
}

#[test]
fn every_demo_page_parses() {
    let pages = fixture_pages();
    assert_eq!(pages.len(), 4, "the fixture pages");
    let mut total = 0;
    for (name, page) in &pages {
        let b = parse(&page.html).unwrap();
        let all = format!("{b:?}");
        assert!(!all.contains("Unknown"), "{name}: an unknown part");
        let found = formulas(&b);
        // One annotation and one `katex` span for each formula.
        assert_eq!(
            found.len(),
            page.html.matches("application/x-tex").count(),
            "{name}"
        );
        assert_eq!(
            found.len(),
            page.html.matches(r#"class="katex""#).count(),
            "{name}"
        );
        assert_eq!(
            found.iter().filter(|(_, display)| *display).count(),
            page.html.matches(r#"class="katex-display""#).count(),
            "{name}"
        );
        assert!(
            found.iter().all(|(tex, _)| !tex.trim().is_empty()),
            "{name}"
        );
        // The headings the API lists are the headings found, in order.
        let ids: Vec<&str> = b
            .iter()
            .filter_map(|x| match x {
                Block::Heading { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        let listed: Vec<&str> = page.headings.iter().map(|h| h.id.as_str()).collect();
        assert_eq!(ids, listed, "{name}");
        total += found.len();
    }
    assert_eq!(total, 148, "formulas in the four pages");
}

#[test]
fn the_demo_pages_show_each_kind_of_block_they_hold() {
    let pages = fixture_pages();
    let has = |name: &str, what: &dyn Fn(&Block) -> bool| {
        let page = &pages.iter().find(|(n, _)| n == name).unwrap().1;
        parse(&page.html).unwrap().iter().any(what)
    };
    assert!(has("page-clausius-statement.json", &|b| matches!(
        b,
        Block::Quote(_)
    )));
    assert!(has("page-ideal-gas-processes.json", &|b| matches!(
        b,
        Block::Figure { src, caption, .. } if src.ends_with(".svg") && !caption.is_empty()
    )));
    assert!(has("page-ideal-gas-processes.json", &|b| matches!(
        b,
        Block::Table { head, rows } if !head.is_empty() && rows.iter().all(|r| r.len() == head.len())
    )));
    assert!(has("page-keplers-laws.json", &|b| matches!(
        b,
        Block::List { ordered: true, items, .. } if items.len() == 3
    )));
    // The demo world holds fifteen pages: a link to any other is a link to
    // a page not written yet.
    let kepler = &pages
        .iter()
        .find(|(n, _)| n == "page-keplers-laws.json")
        .unwrap()
        .1;
    let all = format!("{:?}", parse(&kepler.html).unwrap());
    assert!(all.contains("missing: true"));
}

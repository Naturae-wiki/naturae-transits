//! A figure of a page, checked before it is drawn. The site sends an SVG;
//! the renderer that draws it would also unpack a compressed one, load the
//! pictures it names and follow every `use` however often it is nested.
//! So the bytes are read here first, on the helper thread that fetched
//! them, and only a drawing that is small in every sense is handed on:
//!
//! - not compressed (no gzip header), and with no entity of its own;
//! - at most [`MAX_NODES`] nodes, nested at most [`MAX_DEPTH`] deep;
//! - no `image` and no `feImage` element, and no `href` that leaves the
//!   file: only `#id`;
//! - at most [`MAX_USES`] `use` elements, which draw at most
//!   [`MAX_DRAWN`] nodes once each is replaced by what it names;
//! - a size of its own, shown no larger than the reading column allows.
//!
//! What fails any of these is shown as a figure that could not be loaded.

use std::collections::HashMap;

use iced::advanced::svg::Data;
use iced::widget::svg;

/// The figures of one page that are asked of the site; the rest are shown
/// as not loaded.
pub const FIGURES_PER_PAGE: usize = 40;
/// The most nodes of a figure's file (elements, texts, comments).
pub const MAX_NODES: u32 = 60_000;
/// The deepest an element may sit.
pub const MAX_DEPTH: usize = 64;
/// The most `use` elements.
pub const MAX_USES: usize = 20_000;
/// The most nodes drawn, each `use` counted as what it names.
pub const MAX_DRAWN: u64 = 200_000;
/// A figure is never shown taller than this many times the width it may
/// take.
const MAX_TALL: f32 = 2.0;

/// A figure that passed [`check`], and the size it is shown at.
#[derive(Debug, Clone)]
pub struct Checked {
    pub handle: svg::Handle,
    pub width: f32,
    pub height: f32,
}

impl Checked {
    /// The SVG as it came, to keep with a saved page.
    pub fn source(&self) -> Option<&str> {
        match self.handle.data() {
            Data::Bytes(bytes) => std::str::from_utf8(bytes).ok(),
            Data::Path(_) => None,
        }
    }
}

/// Why a figure is not drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Compressed,
    Entities,
    NotXml,
    NotSvg,
    TooDeep,
    Image,
    OutsideLink,
    TooManyUses,
    TooMuchDrawn,
    NoSize,
}

/// Checks the bytes of a figure and makes the drawing of it, to be shown
/// in a column `column` wide.
pub fn check(bytes: Vec<u8>, column: f32) -> Result<Checked, Refused> {
    let (width, height) = inspect(&bytes)?;
    let (width, height) = fit(width, height, column);
    Ok(Checked {
        handle: svg::Handle::from_memory(bytes),
        width,
        height,
    })
}

/// The size a figure of `width` by `height` is shown at: its own, made
/// smaller (never larger) until it fits the column and is not too tall.
pub fn fit(width: f32, height: f32, column: f32) -> (f32, f32) {
    let column = column.max(1.0);
    let scale = (column / width).min(column * MAX_TALL / height).min(1.0);
    (
        (width * scale).clamp(1.0, column),
        (height * scale).clamp(1.0, column * MAX_TALL),
    )
}

/// Reads the file and gives the size it asks for, in pixels.
pub fn inspect(bytes: &[u8]) -> Result<(f32, f32), Refused> {
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return Err(Refused::Compressed);
    }
    let text = std::str::from_utf8(bytes).map_err(|_| Refused::NotXml)?;
    // A document type is allowed (the wiki's figures name the SVG one),
    // but none that declares entities: they are how a small file becomes
    // a large one.
    if text.contains("<!ENTITY") {
        return Err(Refused::Entities);
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        nodes_limit: MAX_NODES,
    };
    let doc =
        roxmltree::Document::parse_with_options(text, options).map_err(|_| Refused::NotXml)?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" {
        return Err(Refused::NotSvg);
    }
    let mut uses = 0usize;
    let mut ids = HashMap::new();
    // Every node with how deep it sits, without a call inside a call.
    let mut todo = vec![(root, 1usize)];
    while let Some((node, depth)) = todo.pop() {
        if depth > MAX_DEPTH {
            return Err(Refused::TooDeep);
        }
        todo.extend(node.children().map(|child| (child, depth + 1)));
        if !node.is_element() {
            continue;
        }
        match node.tag_name().name() {
            "image" | "feImage" => return Err(Refused::Image),
            "use" => {
                uses += 1;
                if uses > MAX_USES {
                    return Err(Refused::TooManyUses);
                }
            }
            _ => {}
        }
        for attribute in node.attributes() {
            // `href` and `xlink:href` alike, on any element.
            if attribute.name() == "href" && !internal(attribute.value()) {
                return Err(Refused::OutsideLink);
            }
            if attribute.name() == "id" && attribute.namespace().is_none() {
                ids.entry(attribute.value()).or_insert(node);
            }
        }
    }
    let mut weights = HashMap::new();
    let drawn = weight(root, &ids, &mut weights, 0).ok_or(Refused::TooMuchDrawn)?;
    if drawn > MAX_DRAWN {
        return Err(Refused::TooMuchDrawn);
    }
    size(root).ok_or(Refused::NoSize)
}

/// Whether a link stays in the file: `#` and a name.
fn internal(href: &str) -> bool {
    href.trim()
        .strip_prefix('#')
        .is_some_and(|id| !id.is_empty() && !id.contains(['#', '/', ':']))
}

/// The nodes drawn for `node`: itself, what is in it and, for a `use`,
/// what it names. `None` when that is more than [`MAX_DRAWN`], or when a
/// `use` names itself through others.
fn weight<'a>(
    node: roxmltree::Node<'a, 'a>,
    ids: &HashMap<&'a str, roxmltree::Node<'a, 'a>>,
    known: &mut HashMap<roxmltree::NodeId, Option<u64>>,
    hops: usize,
) -> Option<u64> {
    if let Some(found) = known.get(&node.id()) {
        // `None` while it is being counted: a circle.
        return *found;
    }
    // More `use` after `use` than any drawing needs.
    if hops > MAX_DEPTH {
        return None;
    }
    known.insert(node.id(), None);
    let mut total = 1u64;
    for child in node.children().filter(roxmltree::Node::is_element) {
        total = total.checked_add(weight(child, ids, known, hops)?)?;
    }
    if node.tag_name().name() == "use" {
        let named = node
            .attributes()
            .find(|a| a.name() == "href")
            .and_then(|a| a.value().trim().strip_prefix('#'))
            .and_then(|id| ids.get(id));
        if let Some(target) = named {
            total = total.checked_add(weight(*target, ids, known, hops + 1)?)?;
        }
    }
    if total > MAX_DRAWN {
        return None;
    }
    known.insert(node.id(), Some(total));
    Some(total)
}

/// The size the root asks for, in pixels: `width` and `height`, or the
/// size of its `viewBox`.
fn size(root: roxmltree::Node) -> Option<(f32, f32)> {
    let view = root.attribute("viewBox").and_then(|view| {
        let mut numbers = view
            .split([' ', ',', '\t', '\n'])
            .filter(|part| !part.is_empty())
            .map(str::parse::<f32>);
        let (_, _) = (numbers.next()?.ok()?, numbers.next()?.ok()?);
        Some((numbers.next()?.ok()?, numbers.next()?.ok()?))
    });
    let width = root
        .attribute("width")
        .and_then(length)
        .or(view.map(|v| v.0))?;
    let height = root
        .attribute("height")
        .and_then(length)
        .or(view.map(|v| v.1))?;
    let sane = |n: f32| n.is_finite() && n > 0.0 && n <= 1e6;
    (sane(width) && sane(height)).then_some((width, height))
}

/// A length of SVG in pixels; `None` for one that depends on something
/// else (a percentage, a font).
fn length(text: &str) -> Option<f32> {
    let text = text.trim();
    let (number, per_unit) = [
        ("px", 1.0),
        ("pt", 4.0 / 3.0),
        ("pc", 16.0),
        ("mm", 96.0 / 25.4),
        ("cm", 96.0 / 2.54),
        ("in", 96.0),
    ]
    .into_iter()
    .find_map(|(unit, factor)| Some((text.strip_suffix(unit)?, factor)))
    .unwrap_or((text, 1.0));
    Some(number.trim().parse::<f32>().ok()? * per_unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn svg_of(body: &str) -> Vec<u8> {
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="100" height="50" viewBox="0 0 100 50">{body}</svg>"##
        )
        .into_bytes()
    }

    /// Every figure of the demo wiki, made as the wiki's figures are:
    /// they all pass, and are shown no wider than the column.
    #[test]
    fn the_wikis_own_figures_pass() {
        // NATURAE_FIGURES_DIR names another folder of figures, for a run
        // over every figure of the wiki before a change to the limits.
        let root = std::env::var_os("NATURAE_FIGURES_DIR").map_or_else(
            || {
                std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                    .join("../../tools/e2e/wiki-demo/figures")
            },
            std::path::PathBuf::from,
        );
        let mut seen = 0;
        let mut folders = vec![root];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    folders.push(path);
                } else if path.extension().is_some_and(|e| e == "svg") {
                    let bytes = std::fs::read(&path).unwrap();
                    let checked = check(bytes, 728.0);
                    let checked = checked.unwrap_or_else(|why| panic!("{path:?}: {why:?}"));
                    assert!(checked.width <= 728.0 && checked.height <= 1456.0);
                    seen += 1;
                }
            }
        }
        assert!(seen >= 6, "{seen} figures");
        println!("{seen} figures pass");
    }

    #[test]
    fn a_plain_drawing_keeps_its_size_and_units() {
        assert_eq!(
            inspect(&svg_of("<rect width='1' height='1'/>")),
            Ok((100.0, 50.0))
        );
        let pt = br#"<svg xmlns="http://www.w3.org/2000/svg" width="300pt" height="150pt"/>"#;
        assert_eq!(inspect(pt), Ok((400.0, 200.0)));
        let boxed =
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="100%" viewBox="0 0 64 32"/>"#;
        assert_eq!(inspect(boxed), Ok((64.0, 32.0)));
        for unsized_ in [
            r#"<svg xmlns="http://www.w3.org/2000/svg"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="0" height="5"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="-4" height="5"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="1e30" height="5"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="NaN" height="5"/>"#,
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="inf" height="5"/>"#,
        ] {
            assert_eq!(
                inspect(unsized_.as_bytes()),
                Err(Refused::NoSize),
                "{unsized_}"
            );
        }
    }

    /// The size shown comes from the column, whatever the file asks for.
    #[test]
    fn the_size_shown_is_bound_by_the_column() {
        assert_eq!(fit(100.0, 50.0, 728.0), (100.0, 50.0), "never enlarged");
        assert_eq!(fit(1456.0, 728.0, 728.0), (728.0, 364.0));
        let (w, h) = fit(1e6, 1e6, 728.0);
        assert!(w <= 728.0 && h <= 728.0 * MAX_TALL, "{w} x {h}");
        let (w, h) = fit(10.0, 1e6, 728.0);
        assert!(
            (1.0..=728.0).contains(&w) && h <= 728.0 * MAX_TALL,
            "{w} x {h}"
        );
        let (w, h) = fit(1e6, 1.0, 728.0);
        assert!(w <= 728.0 && h >= 1.0, "{w} x {h}");
        let huge = br#"<svg xmlns="http://www.w3.org/2000/svg" width="900000" height="900000"/>"#;
        let checked = check(huge.to_vec(), 728.0).unwrap();
        assert_eq!((checked.width, checked.height), (728.0, 728.0));
    }

    #[test]
    fn a_compressed_file_is_refused_unread() {
        // The header of gzip, then anything.
        let mut bytes = vec![0x1f, 0x8b, 0x08, 0x00];
        bytes.extend_from_slice(&svg_of(""));
        assert_eq!(inspect(&bytes), Err(Refused::Compressed));
        assert!(check(bytes, 728.0).is_err());
    }

    #[test]
    fn entities_and_what_is_not_svg_are_refused() {
        let laughs = br#"<?xml version="1.0"?><!DOCTYPE svg [<!ENTITY a "aaaaaaaaaa"><!ENTITY b "&a;&a;&a;&a;">]><svg xmlns="http://www.w3.org/2000/svg" width="1" height="1"><text>&b;</text></svg>"#;
        assert_eq!(inspect(laughs), Err(Refused::Entities));
        assert_eq!(
            inspect(b"<html width='1' height='1'/>"),
            Err(Refused::NotSvg)
        );
        assert_eq!(inspect(b"<svg width='1' height='1'>"), Err(Refused::NotXml));
        assert_eq!(inspect(&[0xff, 0xfe, 0x00]), Err(Refused::NotXml));
    }

    #[test]
    fn too_many_nodes_or_too_deep_is_refused() {
        let many = svg_of(&"<g/>".repeat(MAX_NODES as usize + 1));
        assert_eq!(inspect(&many), Err(Refused::NotXml));
        let deep = svg_of(&format!(
            "{}{}",
            "<g>".repeat(MAX_DEPTH),
            "</g>".repeat(MAX_DEPTH)
        ));
        assert_eq!(inspect(&deep), Err(Refused::TooDeep));
    }

    #[test]
    fn pictures_and_links_out_of_the_file_are_refused() {
        for body in [
            r#"<image href="file:///etc/hosts" width="1" height="1"/>"#,
            r#"<image xlink:href="data:image/png;base64,AAAA" width="1" height="1"/>"#,
            r##"<image href="#a" width="1" height="1"/>"##,
            r#"<filter id="f"><feImage href="https://elsewhere.example/a.png"/></filter>"#,
            r##"<g><g><filter id="f"><feImage xlink:href="#a"/></filter></g></g>"##,
        ] {
            assert_eq!(inspect(&svg_of(body)), Err(Refused::Image), "{body}");
        }
        for body in [
            r#"<use href="https://elsewhere.example/a.svg#b"/>"#,
            r#"<use xlink:href="other.svg#b"/>"#,
            r#"<use xlink:href="/figures/a/b.svg#c"/>"#,
            r#"<a href="https://elsewhere.example/"><rect width="1" height="1"/></a>"#,
            r#"<a xlink:href="javascript:alert(1)"><rect width="1" height="1"/></a>"#,
            r#"<linearGradient id="g" xlink:href="file:///a#b"/>"#,
            r#"<use href="data:image/svg+xml;base64,AAAA"/>"#,
            r##"<use href="#"/>"##,
            r#"<use href=""/>"#,
            r##"<use href="#a#b"/>"##,
        ] {
            assert_eq!(inspect(&svg_of(body)), Err(Refused::OutsideLink), "{body}");
        }
        // A link to a part of the file itself is what figures are made of.
        let own = r##"<defs><path id="p" d="M0 0L1 1"/></defs><use xlink:href="#p"/><use href="#p" x="2"/>"##;
        assert_eq!(inspect(&svg_of(own)), Ok((100.0, 50.0)));
    }

    #[test]
    fn uses_are_counted_and_what_they_draw_is_too() {
        let one = r##"<use href="#p"/>"##;
        let defs = r#"<defs><path id="p" d="M0 0"/></defs>"#;
        let most = svg_of(&format!("{defs}{}", one.repeat(MAX_USES)));
        assert!(inspect(&most).is_ok());
        let over = svg_of(&format!("{defs}{}", one.repeat(MAX_USES + 1)));
        assert_eq!(inspect(&over), Err(Refused::TooManyUses));

        // Ten uses of ten uses of ...: a few hundred bytes a level, ten
        // times the drawing each.
        let mut body = String::from(r#"<defs><path id="l0" d="M0 0"/>"#);
        for level in 1..=8 {
            let inner = format!(r##"<use href="#l{}"/>"##, level - 1).repeat(10);
            body.push_str(&format!(r#"<g id="l{level}">{inner}</g>"#));
        }
        body.push_str(r##"</defs><use href="#l8"/>"##);
        assert_eq!(inspect(&svg_of(&body)), Err(Refused::TooMuchDrawn));

        // A use that names itself, alone or through another.
        for circle in [
            r##"<use id="a" href="#a"/>"##,
            r##"<g id="a"><use href="#b"/></g><g id="b"><use href="#a"/></g>"##,
        ] {
            assert_eq!(
                inspect(&svg_of(circle)),
                Err(Refused::TooMuchDrawn),
                "{circle}"
            );
        }
        // One that names nothing draws nothing.
        assert!(inspect(&svg_of(r##"<use href="#nowhere"/>"##)).is_ok());
    }
}

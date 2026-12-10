//! Formulas typeset by mathra (LaTeX to SVG in Rust, no JavaScript), drawn
//! by iced's `svg` widget.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use iced::widget::svg;

/// The wiki's `katex-macros.json` (content repository, 2026-12-07). The page
/// API does not send it; see the plan's decision on macros.
pub const MACROS: [(&str, &str); 6] = [
    ("dd", "\\mathrm{d}"),
    ("vers", "\\hat{#1}"),
    ("uI", "\\hat{\\imath}"),
    ("uJ", "\\hat{\\jmath}"),
    ("uK", "\\hat{k}"),
    ("unit", "\\,\\mathrm{#1}"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Face {
    /// STIX Two Math: mathra's default, heavier strokes.
    Stix,
    /// Latin Modern Math: closest to KaTeX's Computer Modern look.
    LatinModern,
}

/// One typeset formula. Sizes are in em of the math font.
#[derive(Debug, Clone)]
pub struct Formula {
    pub handle: svg::Handle,
    pub width: f32,
    pub height: f32,
    /// Below the baseline.
    pub depth: f32,
    /// What a screen reader would say (mathra's speech text).
    pub speech: String,
}

#[derive(Default)]
pub struct Cache {
    map: HashMap<(String, bool), Result<Formula, String>>,
    pub spent: Duration,
}

impl Cache {
    pub fn get(&self, tex: &str, display: bool) -> Option<&Result<Formula, String>> {
        self.map.get(&(tex.to_string(), display))
    }

    /// Typesets every formula not typeset yet.
    pub fn fill(&mut self, formulas: &[(String, bool)], face: Face) {
        let t = Instant::now();
        for (tex, display) in formulas {
            let key = (tex.clone(), *display);
            self.map
                .entry(key)
                .or_insert_with(|| typeset(tex, *display, face));
        }
        self.spent += t.elapsed();
    }

    pub fn failures(&self) -> usize {
        self.map.values().filter(|r| r.is_err()).count()
    }
}

/// One argument after a macro: a `{...}` group or a single token.
fn take_arg(s: &str) -> (String, &str) {
    let s = s.trim_start();
    if let Some(rest) = s.strip_prefix('{') {
        let mut depth = 1;
        for (i, c) in rest.char_indices() {
            match c {
                '{' => depth += 1,
                '}' => {
                    depth -= 1;
                    if depth == 0 {
                        return (rest[..i].to_string(), &rest[i + 1..]);
                    }
                }
                _ => {}
            }
        }
        (rest.to_string(), "")
    } else if let Some(rest) = s.strip_prefix('\\') {
        let n = rest
            .chars()
            .take_while(char::is_ascii_alphabetic)
            .count()
            .max(1);
        let n = rest.char_indices().nth(n).map_or(rest.len(), |(i, _)| i);
        (format!("\\{}", &rest[..n]), &rest[n..])
    } else {
        match s.chars().next() {
            Some(c) => (c.to_string(), &s[c.len_utf8()..]),
            None => (String::new(), ""),
        }
    }
}

/// Expands the wiki's macros (at most one argument, `#1`).
pub fn expand(tex: &str) -> String {
    let mut out = String::new();
    let mut s = tex;
    while let Some(i) = s.find('\\') {
        out.push_str(&s[..i]);
        let rest = &s[i + 1..];
        let n = rest.chars().take_while(char::is_ascii_alphabetic).count();
        let (name, after) = rest.split_at(n);
        if let Some((_, body)) = MACROS.iter().find(|(m, _)| *m == name) {
            if body.contains("#1") {
                let (arg, r) = take_arg(after);
                out.push_str(&body.replace("#1", &arg));
                s = r;
            } else {
                out.push_str(body);
                s = after;
            }
        } else if name.is_empty() {
            // `\\`, `\,` and the like: the backslash and the next character.
            out.push('\\');
            match rest.chars().next() {
                Some(c) => {
                    out.push(c);
                    s = &rest[c.len_utf8()..];
                }
                None => s = "",
            }
        } else {
            out.push('\\');
            out.push_str(name);
            s = after;
        }
    }
    out.push_str(s);
    out
}

fn attr<'a>(head: &'a str, key: &str) -> Option<&'a str> {
    let k = format!(" {key}=\"");
    let i = head.find(&k)? + k.len();
    Some(&head[i..i + head[i..].find('"')?])
}

fn em(v: &str) -> Option<f32> {
    v.trim().trim_end_matches("em").parse().ok()
}

pub fn typeset(tex: &str, display: bool, face: Face) -> Result<Formula, String> {
    let mut opts = mathra::Options {
        display,
        strict: true,
        ..mathra::Options::default()
    };
    if face == Face::LatinModern {
        opts.font = mathra::font::MathFont::LatinModern;
    }
    let out = mathra::convert(&expand(tex), &opts).map_err(|e| e.to_string())?;
    let svg = out.svg;
    let end = svg.find('>').ok_or("no svg header")?;
    let head = &svg[..end];
    let width = attr(head, "width").and_then(em).ok_or("no width")?;
    let height = attr(head, "height").and_then(em).ok_or("no height")?;
    let depth = attr(head, "style")
        .and_then(|s| s.strip_prefix("vertical-align:"))
        .and_then(em)
        .map_or(0.0, |v| -v);
    // The metadata (the formula's tree as JSON) is not drawn: drop it, and
    // give the drawing a size in plain units so the rasteriser needs no font
    // size to resolve `em`.
    let mut body = svg.clone();
    if let (Some(a), Some(b)) = (body.find("<metadata>"), body.find("</metadata>")) {
        body.replace_range(a..b + "</metadata>".len(), "");
    }
    let body = body
        .replacen(
            &format!("width=\"{}\"", attr(head, "width").unwrap_or_default()),
            &format!("width=\"{}\"", width * 100.0),
            1,
        )
        .replacen(
            &format!("height=\"{}\"", attr(head, "height").unwrap_or_default()),
            &format!("height=\"{}\"", height * 100.0),
            1,
        );
    Ok(Formula {
        handle: svg::Handle::from_memory(body.into_bytes()),
        width,
        height,
        depth,
        speech: out.speech,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn macros_expand_like_katex() {
        assert_eq!(expand(r"\dd x"), r"\mathrm{d} x");
        assert_eq!(expand(r"\vers{n}\cdot\vers r"), r"\hat{n}\cdot\hat{r}");
        assert_eq!(expand(r"50\unit{W/(m\,K)}"), r"50\,\mathrm{W/(m\,K)}");
        assert_eq!(expand(r"\ddot x\uI"), r"\ddot x\hat{\imath}");
    }

    #[test]
    fn a_formula_has_size_and_depth() {
        let f = typeset(r"\frac{p}{q}", false, Face::Stix).unwrap();
        assert!(f.width > 0.3 && f.height > 1.0 && f.depth > 0.2, "{f:?}");
    }

    #[test]
    fn every_fixture_formula_typesets() {
        for (name, json) in crate::fixtures::ALL {
            let page: crate::page::Page = serde_json::from_str(json).unwrap();
            for (tex, display) in crate::blocks::formulas(&crate::blocks::parse(&page.html)) {
                for face in [Face::Stix, Face::LatinModern] {
                    assert!(typeset(&tex, display, face).is_ok(), "{name}: {tex}");
                }
            }
        }
    }
}

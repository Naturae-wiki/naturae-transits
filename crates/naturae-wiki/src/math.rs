//! Formulas: the TeX of a page's KaTeX annotations, typeset to SVG by
//! mathra (in Rust, no JavaScript) in STIX Two Math, the one math face of
//! the app.
//!
//! Three things happen to a formula before mathra sees it:
//!
//! 1. The wiki's own macros are expanded ([`Macros`]): the page API sends
//!    `\dd`, `\unit{…}` and the others as written.
//! 2. A prime that goes with a subscript is rewritten so that the two are
//!    stacked ([`stack_primes`]): mathra 1.12 sets them side by side.
//! 3. The formula is typeset strictly: what mathra cannot set is an error
//!    that carries the TeX ([`Failed`]), for the app to show as source in
//!    the code face. A formula is never left blank.
//!
//! Nothing here draws: a [`Formula`] is the SVG's bytes and its size in em.

use std::collections::{BTreeMap, HashMap};

/// The wiki's `katex-macros.json` (content repository, 2026-12-07): the
/// macros the app knows when the site has not sent its list.
pub const BUILT_IN: [(&str, &str); 6] = [
    ("dd", "\\mathrm{d}"),
    ("vers", "\\hat{#1}"),
    ("uI", "\\hat{\\imath}"),
    ("uJ", "\\hat{\\jmath}"),
    ("uK", "\\hat{k}"),
    ("unit", "\\,\\mathrm{#1}"),
];

/// A macro may use another, this many deep; the expansion of one formula
/// may grow to this many bytes. Past either, the formula is an error.
const MAX_MACRO_DEPTH: u8 = 8;
const MAX_EXPANDED_BYTES: usize = 64 * 1024;

/// The wiki's macros: a name (without its backslash) and a body, where
/// `#1` to `#9` stand for the arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Macros(BTreeMap<String, String>);

impl Default for Macros {
    fn default() -> Self {
        Macros::built_in()
    }
}

impl Macros {
    /// The six macros of [`BUILT_IN`].
    pub fn built_in() -> Self {
        Macros(
            BUILT_IN
                .iter()
                .map(|(n, b)| (n.to_string(), b.to_string()))
                .collect(),
        )
    }

    /// The site's list, in the shape of its `katex-macros.json`: one JSON
    /// object, `{"\\dd": "\\mathrm{d}", …}`. `None` when the text is not
    /// such an object or names no macro.
    pub fn from_katex_json(json: &str) -> Option<Self> {
        let map: serde_json::Map<String, serde_json::Value> = serde_json::from_str(json).ok()?;
        let list: BTreeMap<String, String> = map
            .iter()
            .filter_map(|(name, body)| {
                let name = name.strip_prefix('\\').unwrap_or(name);
                let named = !name.is_empty() && name.chars().all(|c| c.is_ascii_alphabetic());
                named.then_some((name.to_string(), body.as_str()?.to_string()))
            })
            .collect();
        (!list.is_empty()).then_some(Macros(list))
    }

    /// The site's list when it has one, else the built-in six. The site's
    /// list replaces the built-in one whole: it is what the website itself
    /// typesets with.
    pub fn site_or_built_in(site_json: Option<&str>) -> Self {
        site_json
            .and_then(Macros::from_katex_json)
            .unwrap_or_default()
    }

    fn body(&self, name: &str) -> Option<&str> {
        self.0.get(name).map(String::as_str)
    }

    /// The formula with every macro replaced by its body.
    pub fn expand(&self, tex: &str) -> Result<String, String> {
        let mut out = String::with_capacity(tex.len() + 16);
        self.expand_into(tex, &mut out, 0)?;
        Ok(out)
    }

    fn expand_into(&self, tex: &str, out: &mut String, depth: u8) -> Result<(), String> {
        if depth > MAX_MACRO_DEPTH {
            return Err("the wiki's macros use each other too deep".into());
        }
        let mut s = tex;
        while let Some(i) = s.find('\\') {
            out.push_str(&s[..i]);
            let rest = &s[i + 1..];
            let n = rest.chars().take_while(char::is_ascii_alphabetic).count();
            let (name, after) = rest.split_at(n);
            if let Some(body) = self.body(name) {
                let wanted = (1..=9u8)
                    .rev()
                    .find(|k| body.contains(&format!("#{k}")))
                    .unwrap_or(0);
                let mut args = Vec::new();
                let mut r = after;
                for _ in 0..wanted {
                    let (arg, next) = take_arg(r);
                    args.push(arg);
                    r = next;
                }
                // The body may use other macros, and so may the arguments.
                self.expand_into(&substitute(body, &args), out, depth + 1)?;
                s = r;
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
            if out.len() > MAX_EXPANDED_BYTES {
                return Err("the formula grows too long when its macros are expanded".into());
            }
        }
        out.push_str(s);
        Ok(())
    }
}

/// A macro's body with `#1`… replaced by the arguments.
fn substitute(body: &str, args: &[String]) -> String {
    let mut out = String::with_capacity(body.len());
    let mut chars = body.chars().peekable();
    while let Some(c) = chars.next() {
        let digit = chars.peek().and_then(|d| d.to_digit(10));
        match (c, digit) {
            ('#', Some(k)) if (1..=9).contains(&k) => {
                chars.next();
                if let Some(a) = args.get(k as usize - 1) {
                    out.push_str(a);
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// A `{…}` group at the start of `s`: what it holds and what follows it.
fn group(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix('{')?;
    let mut depth = 1;
    let mut escaped = false;
    for (i, c) in rest.char_indices() {
        if escaped {
            escaped = false;
            continue;
        }
        match c {
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some((&rest[..i], &rest[i + 1..]));
                }
            }
            _ => {}
        }
    }
    None
}

/// A control sequence at the start of `s` (`\alpha`, `\,`), and what follows.
fn control(s: &str) -> Option<(&str, &str)> {
    let rest = s.strip_prefix('\\')?;
    let letters = rest.chars().take_while(char::is_ascii_alphabetic).count();
    let n = if letters > 0 {
        letters
    } else {
        rest.chars().next().map_or(0, char::len_utf8)
    };
    Some(s.split_at(1 + n))
}

/// One argument after a macro: a `{...}` group or a single token.
fn take_arg(s: &str) -> (String, &str) {
    let s = s.trim_start();
    if let Some((inner, rest)) = group(s) {
        (inner.to_string(), rest)
    } else if let Some(rest) = s.strip_prefix('{') {
        // Never closed: all of it.
        (rest.to_string(), "")
    } else if let Some((token, rest)) = control(s) {
        (token.to_string(), rest)
    } else {
        match s.chars().next() {
            Some(c) => (c.to_string(), &s[c.len_utf8()..]),
            None => (String::new(), ""),
        }
    }
}

/// Commands whose argument is words, not math: a `'` there is an apostrophe.
const TEXT_COMMANDS: [&str; 10] = [
    "text",
    "textrm",
    "textbf",
    "textit",
    "textsf",
    "texttt",
    "textnormal",
    "mbox",
    "label",
    "tag",
];

/// What a `_` or `^` applies to, at the start of `s`: a group, a control
/// word or one character, as written (braces kept), and what follows.
fn script_arg(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start_matches(' ');
    if s.starts_with('{') {
        let (_, rest) = group(s)?;
        return Some(s.split_at(s.len() - rest.len()));
    }
    if s.starts_with('\\') {
        return control(s);
    }
    let c = s.chars().next()?;
    if matches!(c, '\'' | '^' | '_' | '}' | '&') {
        return None;
    }
    Some(s.split_at(c.len_utf8()))
}

/// How many primes an exponent is, when it is nothing else: `'`, `{''}`,
/// `\prime`, `{\prime\prime}`.
fn only_primes(arg: &str) -> Option<usize> {
    let mut s = group(arg).map_or(arg, |(inner, _)| inner).trim();
    let mut n = 0;
    while !s.is_empty() {
        if let Some(rest) = s.strip_prefix('\'') {
            s = rest;
        } else if let Some(rest) = s.strip_prefix("\\prime")
            && !rest.starts_with(|c: char| c.is_ascii_alphabetic())
        {
            s = rest;
        } else {
            return None;
        }
        n += 1;
        s = s.trim_start();
    }
    (n > 0).then_some(n)
}

/// The primes at the start of `s`: how many, and what follows.
fn primes(s: &str) -> Option<(usize, &str)> {
    let n = s.bytes().take_while(|b| *b == b'\'').count();
    (n > 0).then(|| (n, &s[n..]))
}

fn starts_with_script(s: &str, mark: char) -> bool {
    s.trim_start_matches(' ').starts_with(mark)
}

/// The subscript and the primes as mathra stacks them: the primes as an
/// exponent it does not take for a prime of its own.
fn stacked(sub: &str, primes: usize, out: &mut String) {
    out.push('_');
    match group(sub) {
        Some((inner, _)) => {
            out.push('{');
            out.push_str(&stack_primes(inner));
            out.push('}');
        }
        None => out.push_str(sub),
    }
    out.push_str("^{\\mathord{");
    out.push_str(&"'".repeat(primes));
    out.push_str("}}");
}

/// Rewrites a prime that goes with a subscript so that mathra stacks them.
///
/// TeX and KaTeX set the prime of `v_1'` above the subscript. mathra 1.12
/// sets the two side by side (`v′₁`, 0.3 em wider), also for `v'_1` and
/// `v_1^{\prime}`. It does stack them when the prime is not the exponent
/// itself but inside something: `v_1^{\mathord{'}}`. This function writes
/// that form for a subscript with primes, in either order, and for
/// `^{\prime}` and `^\prime` written out.
///
/// It leaves alone: a prime without a subscript (`x'`, `f''(x)`), a prime
/// followed by an exponent (`x'^2`, `x_1'^2`: mathra stacks those itself),
/// and anything inside `\text{…}`.
///
/// To drop when mathra sets `v_1'` right: the test
/// `mathra_still_sets_a_prime_beside_its_subscript` fails on that day.
pub fn stack_primes(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len() + 16);
    let mut s = tex;
    while let Some(c) = s.chars().next() {
        match c {
            '\\' => {
                let (token, rest) = control(s).unwrap_or((s, ""));
                out.push_str(token);
                s = rest;
                if TEXT_COMMANDS.contains(&&token[1..])
                    && let Some((_, after)) = group(s)
                {
                    // Words, kept as they are.
                    out.push_str(&s[..s.len() - after.len()]);
                    s = after;
                }
            }
            '_' => {
                let found = script_arg(&s[1..]).and_then(|(sub, after)| {
                    let after = after.trim_start_matches(' ');
                    if let Some((n, rest)) = primes(after) {
                        return (!starts_with_script(rest, '^')).then_some((sub, n, rest));
                    }
                    // `x_1^{\prime}` and `x_1^\prime`.
                    let (sup, rest) = script_arg(after.strip_prefix('^')?)?;
                    Some((sub, only_primes(sup)?, rest))
                });
                match found {
                    Some((sub, n, rest)) => {
                        stacked(sub, n, &mut out);
                        s = rest;
                    }
                    None => {
                        out.push('_');
                        s = &s[1..];
                    }
                }
            }
            '\'' | '^' => {
                // `x'_1`, `x''_{ij}`, `x^{\prime}_1`: the primes first.
                let found = if c == '^' {
                    script_arg(&s[1..]).and_then(|(sup, rest)| Some((only_primes(sup)?, rest)))
                } else {
                    primes(s)
                }
                .and_then(|(n, rest)| {
                    let (sub, rest) = script_arg(rest.trim_start_matches(' ').strip_prefix('_')?)?;
                    (!starts_with_script(rest, '^')).then_some((sub, n, rest))
                });
                match found {
                    Some((sub, n, rest)) => {
                        stacked(sub, n, &mut out);
                        s = rest;
                    }
                    None => {
                        // Every prime of a run at once: none of them goes
                        // with a subscript.
                        let run = if c == '^' {
                            1
                        } else {
                            primes(s).map_or(1, |(n, _)| n)
                        };
                        out.push_str(&s[..run]);
                        s = &s[run..];
                    }
                }
            }
            _ => {
                out.push(c);
                s = &s[c.len_utf8()..];
            }
        }
    }
    out
}

/// One typeset formula. Sizes are in em of the math font.
#[derive(Debug, Clone, PartialEq)]
pub struct Formula {
    /// The drawing: an SVG file in one colour (`currentColor`), for the app
    /// to tint with the text's colour. Its `width` and `height` are in plain
    /// units, 100 to the em, so that a rasteriser needs no font size.
    pub svg: Vec<u8>,
    pub width: f32,
    pub height: f32,
    /// How far the drawing goes below the baseline.
    pub depth: f32,
    /// What a screen reader would say (mathra's speech text, in English).
    pub speech: String,
}

/// A formula that could not be typeset: its TeX, to show in its place, and
/// why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failed {
    /// The source as the page wrote it, macros unexpanded.
    pub tex: String,
    pub reason: String,
}

impl std::fmt::Display for Failed {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.reason, self.tex)
    }
}

impl std::error::Error for Failed {}

fn attr<'a>(head: &'a str, key: &str) -> Option<&'a str> {
    let k = format!(" {key}=\"");
    let i = head.find(&k)? + k.len();
    Some(&head[i..i + head[i..].find('"')?])
}

fn em(v: &str) -> Option<f32> {
    v.trim().trim_end_matches("em").parse().ok()
}

fn convert(tex: &str, display: bool) -> Result<mathra::Output, String> {
    // STIX Two Math is mathra's default face; strict, as TeX is.
    let opts = mathra::Options {
        display,
        strict: true,
        ..mathra::Options::default()
    };
    mathra::convert(tex, &opts).map_err(|e| e.to_string())
}

/// Typesets one formula: `display` for a formula on its own line.
pub fn typeset(tex: &str, display: bool, macros: &Macros) -> Result<Formula, Failed> {
    set(tex, display, macros).map_err(|reason| Failed {
        tex: tex.to_string(),
        reason,
    })
}

fn set(tex: &str, display: bool, macros: &Macros) -> Result<Formula, String> {
    let expanded = macros.expand(tex)?;
    let stacked = stack_primes(&expanded);
    let out = convert(&stacked, display)?;
    // The rewrite changes how mathra reads the prime aloud ("to the power,
    // prime"): the words come from the formula as written.
    let speech = if stacked == expanded {
        out.speech
    } else {
        convert(&expanded, display).map_or(out.speech, |o| o.speech)
    };
    let svg = out.svg;
    let end = svg.find('>').ok_or("no svg header")?;
    let head = &svg[..end];
    let (w, h) = (
        attr(head, "width").ok_or("no width")?,
        attr(head, "height").ok_or("no height")?,
    );
    let width = em(w).ok_or("no width")?;
    let height = em(h).ok_or("no height")?;
    let depth = attr(head, "style")
        .and_then(|s| s.strip_prefix("vertical-align:"))
        .and_then(em)
        .map_or(0.0, |v| -v);
    // Sizes in plain units, and without the metadata (the formula's tree as
    // JSON), which is not drawn.
    let mut body = svg
        .replacen(
            &format!("width=\"{w}\""),
            &format!("width=\"{:.1}\"", width * 100.0),
            1,
        )
        .replacen(
            &format!("height=\"{h}\""),
            &format!("height=\"{:.1}\"", height * 100.0),
            1,
        );
    if let (Some(a), Some(b)) = (body.find("<metadata>"), body.find("</metadata>"))
        && a < b
    {
        body.replace_range(a..b + "</metadata>".len(), "");
    }
    Ok(Formula {
        svg: body.into_bytes(),
        width,
        height,
        depth,
        speech,
    })
}

/// The formulas of the pages in hand, each typeset once.
#[derive(Debug, Default)]
pub struct Formulas {
    macros: Macros,
    map: HashMap<(String, bool), Result<Formula, Failed>>,
}

impl Formulas {
    pub fn new(macros: Macros) -> Self {
        Formulas {
            macros,
            map: HashMap::new(),
        }
    }

    /// Typesets every formula of `(tex, display)` not typeset yet (the list
    /// of [`crate::blocks::formulas`]).
    pub fn typeset_all(&mut self, formulas: &[(String, bool)]) {
        for (tex, display) in formulas {
            if !self.map.contains_key(&(tex.clone(), *display)) {
                let done = typeset(tex, *display, &self.macros);
                self.map.insert((tex.clone(), *display), done);
            }
        }
    }

    /// A formula typeset before, or its failure; `None` when it was never
    /// asked for.
    pub fn get(&self, tex: &str, display: bool) -> Option<&Result<Formula, Failed>> {
        self.map.get(&(tex.to_string(), display))
    }

    /// The formulas that are shown as their TeX, for the app's debug log.
    pub fn failures(&self) -> impl Iterator<Item = &Failed> {
        self.map.values().filter_map(|r| r.as_ref().err())
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

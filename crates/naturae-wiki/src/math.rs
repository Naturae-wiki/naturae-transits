//! Formulas: the TeX of a page's KaTeX annotations, typeset to SVG by
//! mathra (in Rust, no JavaScript) in STIX Two Math, the one math face of
//! the app.
//!
//! Three things happen to a formula before mathra sees it:
//!
//! 1. The wiki's own macros are expanded ([`Macros`]): the page API sends
//!    `\dd`, `\unit{…}` and the others as written.
//! 2. Every prime is rewritten as an exponent ([`raise_primes`]): mathra
//!    1.12 sets a prime beside its subscript, and too low in small sizes.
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
pub const MAX_EXPANDED_BYTES: usize = 64 * 1024;
const TOO_LONG: &str = "the formula is too long to typeset";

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
        // Every formula, with or without a backslash in it: one that is
        // too long as written is never handed to the typesetter.
        if tex.len() > MAX_EXPANDED_BYTES {
            return Err(TOO_LONG.into());
        }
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
        // The text after the last backslash counts as well.
        if out.len() > MAX_EXPANDED_BYTES {
            return Err(TOO_LONG.into());
        }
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

/// Commands that put a mark over their argument. A script set on top of
/// one would stand beside the mark, not beside the letter.
const ACCENTS: [&str; 18] = [
    "vec",
    "hat",
    "bar",
    "dot",
    "ddot",
    "dddot",
    "tilde",
    "check",
    "breve",
    "acute",
    "grave",
    "mathring",
    "widehat",
    "widetilde",
    "overline",
    "overrightarrow",
    "overleftarrow",
    "overleftrightarrow",
];

/// Scripts inside scripts are read this deep; deeper ones stay as written.
const MAX_SCRIPT_DEPTH: u8 = 32;

/// What a `_` or `^` applies to, at the start of `s`, as written (braces
/// kept), and what follows: a group, one character, or a control word with
/// the groups right after it (`\mathrm{c}`, `\frac{a}{b}`).
fn script_arg(s: &str) -> Option<(&str, &str)> {
    let s = s.trim_start_matches(' ');
    if s.starts_with('{') {
        let (_, rest) = group(s)?;
        return Some(s.split_at(s.len() - rest.len()));
    }
    if s.starts_with('\\') {
        let (token, mut rest) = control(s)?;
        if token[1..].starts_with(|c: char| c.is_ascii_alphabetic()) {
            while let Some((_, after)) = group(rest) {
                rest = after;
            }
        }
        return Some(s.split_at(s.len() - rest.len()));
    }
    let c = s.chars().next()?;
    if matches!(c, '\'' | '^' | '_' | '}' | '&') {
        return None;
    }
    Some(s.split_at(c.len_utf8()))
}

/// Whether a script is words (`_\text{eff}`): kept as written.
fn is_words(arg: &str) -> bool {
    control(arg).is_some_and(|(token, _)| TEXT_COMMANDS.contains(&&token[1..]))
}

/// The primes an exponent starts with, and the rest of it: `'`, `{''}`,
/// `\prime`, `{\prime\prime}` are primes and nothing more, `{\prime 2}` is
/// one prime and `2`. The rest keeps no braces.
fn leading_primes(arg: &str) -> (usize, &str) {
    let grouped = group(arg).map(|(inner, _)| inner);
    let mut s = grouped.unwrap_or(arg).trim();
    let mut n = 0;
    loop {
        if let Some(rest) = s.strip_prefix('\'') {
            s = rest;
        } else if let Some(rest) = s.strip_prefix("\\prime")
            && !rest.starts_with(|c: char| c.is_ascii_alphabetic())
        {
            s = rest;
        } else {
            break;
        }
        n += 1;
        s = s.trim_start();
    }
    match (n, grouped) {
        // No prime: the exponent as written.
        (0, _) => (0, arg),
        _ => (n, s),
    }
}

/// The primes at the start of `s`: how many, and what follows.
fn primes(s: &str) -> Option<(usize, &str)> {
    let n = s.bytes().take_while(|b| *b == b'\'').count();
    (n > 0).then(|| (n, &s[n..]))
}

/// One of the scripts after a base, as written.
enum Script<'a> {
    Primes(usize),
    Sub(&'a str),
    Sup(&'a str),
}

/// The scripts at the start of `s` (primes, `_…` and `^…` in any order,
/// spaces between them), and what follows.
fn scripts(s: &str) -> (Vec<Script<'_>>, &str) {
    let mut found = Vec::new();
    let mut s = s;
    loop {
        let t = s.trim_start_matches(' ');
        if let Some((n, rest)) = primes(t) {
            found.push(Script::Primes(n));
            s = rest;
        } else if let Some((arg, rest)) = t.strip_prefix('_').and_then(script_arg) {
            found.push(Script::Sub(arg));
            s = rest;
        } else if let Some((arg, rest)) = t.strip_prefix('^').and_then(script_arg) {
            found.push(Script::Sup(arg));
            s = rest;
        } else {
            return (found, s);
        }
    }
}

/// A script with the primes inside it raised too; words stay as written.
fn raised_arg(arg: &str, depth: u8, out: &mut String) {
    if is_words(arg) {
        out.push_str(arg);
    } else {
        raise_into(arg, depth + 1, out);
    }
}

/// What the scripts stand after.
#[derive(Clone, Copy, PartialEq)]
enum Base {
    Digit,
    Accented,
    Other,
}

/// The scripts of one base, written so that mathra sets the primes right.
fn write_scripts(found: &[Script<'_>], base: Base, depth: u8, out: &mut String) {
    let mut count = 0;
    let mut sub = None;
    let mut exponent: Option<&str> = None;
    // TeX's own order only: one subscript, the primes, then one exponent.
    let mut plain = true;
    for script in found {
        match script {
            Script::Primes(n) => {
                plain &= exponent.is_none();
                count += n;
            }
            Script::Sub(arg) => {
                plain &= sub.is_none();
                sub = Some(*arg);
            }
            Script::Sup(arg) => {
                plain &= exponent.is_none();
                let (n, rest) = if is_words(arg) {
                    (0, *arg)
                } else {
                    leading_primes(arg)
                };
                count += n;
                if !rest.is_empty() {
                    exponent = Some(rest);
                }
            }
        }
    }
    if count == 0 || !plain {
        // No prime, or an order TeX refuses (`x^2'`): as written.
        for script in found {
            match script {
                Script::Primes(n) => out.push_str(&"'".repeat(*n)),
                Script::Sub(arg) => {
                    out.push('_');
                    raised_arg(arg, depth, out);
                }
                Script::Sup(arg) => {
                    out.push('^');
                    raised_arg(arg, depth, out);
                }
            }
        }
        return;
    }
    // mathra raises an exponent with the height of what it stands on: over
    // an arrow, and to the top of a digit. On an empty base it has the
    // height of a prime after a letter: so for an accented base, with its
    // subscript, and for the mark of an arc minute.
    if base == Base::Accented || (base == Base::Digit && sub.is_none()) {
        out.push_str("{}");
    }
    if let Some(arg) = sub {
        out.push('_');
        raised_arg(arg, depth, out);
    }
    out.push_str("^{\\mathord{");
    out.push_str(&"'".repeat(count));
    out.push('}');
    if let Some(rest) = exponent {
        raised_arg(rest, depth, out);
    }
    out.push('}');
}

/// Rewrites every prime as an exponent mathra does not take for a prime of
/// its own: `x'` becomes `x^{\mathord{'}}`.
///
/// mathra 1.12 sets a prime it recognises (`x'`, `x^{\prime}`) with the
/// font's own raised glyph beside the base, whatever is around it. Two
/// things come out wrong:
///
/// - with a subscript the two are side by side (`v′₁`, 0.3 em wider), where
///   TeX and KaTeX set the prime above the subscript;
/// - in small sizes (an exponent, a subscript, a fraction in a line of
///   text) and before an exponent (`x'^2`) the prime stays at the height of
///   the letter, and after a tall bracket it does not follow the bracket
///   up.
///
/// A prime inside something (`^{\mathord{'}}`) is set as any exponent, and
/// right in all of these. So the scripts of a base are written again as:
/// the subscript, then one exponent that holds the primes and what the
/// exponent had (`x_1'^2` becomes `x_1^{\mathord{'}2}`); `^{\prime}`,
/// `^\prime` and `^{\prime 2}` written out count as primes.
///
/// mathra raises an exponent with the height of its base, where TeX does
/// not for one character. Two bases get their primed scripts on an empty
/// base instead, which sets the prime at the height it has after a letter:
///
/// - a digit: the prime is an arc minute (`42'\,58''`) or a label (`2'`),
///   written `42{}^{\mathord{'}}`, and not a mark on top of the digit;
/// - an accented letter (`\vec{v}'`, `\hat{x}_1'`), written
///   `\vec{v}{}^{\mathord{'}}` and `\hat{x}{}_1^{\mathord{'}}`: on the
///   accent itself the prime runs into the arrow.
///
/// It leaves alone: anything inside `\text{…}`, an order of scripts TeX
/// refuses (`x^2'`), and a `\prime` that is not at the start of an exponent.
///
/// To drop when mathra sets primes right: the tests
/// `mathra_still_sets_a_prime_beside_its_subscript` and
/// `mathra_still_sets_a_prime_low_in_small_sizes` fail on that day, each
/// for its half.
pub fn raise_primes(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len() + 16);
    raise_into(tex, 0, &mut out);
    out
}

fn raise_into(tex: &str, depth: u8, out: &mut String) {
    if depth > MAX_SCRIPT_DEPTH {
        out.push_str(tex);
        return;
    }
    let start = out.len();
    // Where the argument of an accent ended, when it is the last thing read.
    let mut accent_end = None;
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
                } else if ACCENTS.contains(&&token[1..])
                    && let Some((arg, after)) = script_arg(s)
                {
                    out.push_str(&s[..s.len() - after.len() - arg.len()]);
                    raise_into(arg, depth + 1, out);
                    accent_end = Some(out.len());
                    s = after;
                }
            }
            '\'' | '^' | '_' => {
                let (found, rest) = scripts(s);
                if found.is_empty() {
                    // A `^` or `_` with nothing to apply to.
                    out.push(c);
                    s = &s[1..];
                } else {
                    let before = out[start..].trim_end_matches(' ');
                    let base = if accent_end == Some(start + before.len()) {
                        Base::Accented
                    } else if before.ends_with(|b: char| b.is_ascii_digit()) {
                        Base::Digit
                    } else {
                        Base::Other
                    };
                    write_scripts(&found, base, depth, out);
                    s = rest;
                }
            }
            _ => {
                out.push(c);
                s = &s[c.len_utf8()..];
            }
        }
    }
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
    let raised = raise_primes(&expanded);
    let out = if raised == expanded {
        convert(&expanded, display)?
    } else {
        // The rewrite changes how mathra reads the prime aloud ("to the
        // power, prime"): the words come from the formula as written. And
        // what mathra sets as written is never lost to the rewrite.
        let written = convert(&expanded, display)?;
        match convert(&raised, display) {
            Ok(set) => mathra::Output {
                speech: written.speech,
                ..set
            },
            Err(_) => written,
        }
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
        speech: out.speech,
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

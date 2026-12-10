//! The brand mark: the small galaxy of dots next to "Naturae".
//!
//! It is the `#small` symbol of the website's mark.svg (copied as
//! assets/mark.svg), drawn dot by dot on a canvas so it can move the way
//! the site moves it. The site's CSS, inside that file:
//!
//! - each dot of `.pulse` runs the `pulse` keyframes over 4.5 s, forever,
//!   after its own `animation-delay`: at 11 % it has moved by its own
//!   (`--dx`, `--dy`) and grown 1.6 times; at 22 % it is back past its place
//!   by 0.45 of that move and 0.85 times its size; from 32 % to the end of
//!   the loop it rests;
//! - the core (`.pulse-core`) runs `pulse-core`: 1.25 times at 9 %,
//!   0.95 times at 17 %, at rest from 24 %;
//! - every step between two keyframes uses `ease-in-out`;
//! - with `prefers-reduced-motion` nothing moves.
//!
//! The dot table comes from the SVG at start-up; the keyframes are copied
//! below, and a test checks they still match the SVG's style.

use std::cell::Cell;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Action, Cache, Geometry, Path};
use iced::{Color, Element, Point, Rectangle, Renderer, Theme, mouse, window};

/// The website's mark, unchanged.
const SVG: &str = include_str!("../assets/mark.svg");

/// Length of one loop, in seconds (`animation: pulse 4.5s`).
pub const PERIOD: f32 = 4.5;

/// Steps per second, for a mark `size` points wide. A dot moves at most
/// about 0.1 of the mark's width per second, so at the sidebar size (26)
/// 15 steps move it by less than a fifth of a point each, and a big mark
/// gets more steps. Each step redraws the whole window (iced has no
/// partial redraw), which costs about 0.3 % of a core per step per second
/// on an M-series Mac, so the rate is kept as low as looks smooth.
fn steps_per_second(size: f32) -> f64 {
    f64::from(size * 0.6).clamp(15.0, 60.0).round()
}

/// How long after a step its redraw is asked for, in seconds: a bit more
/// than the scan line's 33 ms tick.
const LATE: f64 = 0.035;

/// The symbol is drawn in a 64 x 64 box.
const VIEW_BOX: f32 = 64.0;
/// Growing dots may leave the box (the site sets `overflow: visible`), so
/// the canvas draws this much past its edges, in symbol units.
const BLEED: f32 = 4.0;

/// `pulse` keyframes: (time in the loop, share of the dot's move, scale).
const PULSE: [(f32, f32, f32); 5] = [
    (0.00, 0.0, 1.0),
    (0.11, 1.0, 1.6),
    (0.22, -0.45, 0.85),
    (0.32, 0.0, 1.0),
    (1.00, 0.0, 1.0),
];

/// `pulse-core` keyframes: (time in the loop, scale).
const PULSE_CORE: [(f32, f32); 5] = [
    (0.00, 1.0),
    (0.09, 1.25),
    (0.17, 0.95),
    (0.24, 1.0),
    (1.00, 1.0),
];

/// One dot of the `.pulse` group.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Dot {
    x: f32,
    y: f32,
    r: f32,
    opacity: f32,
    /// `animation-delay`, in seconds.
    delay: f32,
    /// `--dx`, `--dy`: where the dot goes at the top of its pulse.
    dx: f32,
    dy: f32,
}

/// One circle of the core, centred on the middle of the box.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Ring {
    r: f32,
    color: Color,
}

struct Symbol {
    dots: Vec<Dot>,
    core: Vec<Ring>,
    /// Centre of the core, where it grows from.
    centre: Point,
    /// Time in the loop after which nothing moves until the next loop.
    rest_from: f32,
}

static SYMBOL: LazyLock<Symbol> = LazyLock::new(|| parse(SVG));

/// One filled circle of the mark at rest, in the symbol's 64 x 64 box.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Disc {
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// The core's own colour; `None` for a dot, which takes the colour of
    /// whoever draws it.
    pub color: Option<Color>,
    pub opacity: f32,
}

/// The mark at rest, back to front, for drawings made outside a window
/// (the app icon, examples/icon.rs): the same circles the canvas draws.
pub fn at_rest() -> Vec<Disc> {
    let symbol = &*SYMBOL;
    let dots = symbol.dots.iter().map(|d| Disc {
        x: d.x,
        y: d.y,
        r: d.r,
        color: None,
        opacity: d.opacity,
    });
    let core = symbol.core.iter().map(|ring| Disc {
        x: symbol.centre.x,
        y: symbol.centre.y,
        r: ring.r,
        color: Some(Color {
            a: 1.0,
            ..ring.color
        }),
        opacity: ring.color.a,
    });
    dots.chain(core).collect()
}

/// Reads the `#small` symbol out of the SVG text. The file is ours and
/// simple, so plain string search is enough.
fn parse(svg: &str) -> Symbol {
    let start = svg
        .find(r#"<symbol id="small""#)
        .expect("mark.svg has #small");
    let body = &svg[start..];
    let body = &body[..body.find("</symbol>").expect("#small is closed")];
    let split = body
        .find(r#"class="pulse-core""#)
        .expect("#small has a core");
    let circles = |part: &str| -> Vec<String> {
        part.split("<circle")
            .skip(1)
            .map(|c| c[..c.find("/>").expect("circle is closed")].to_string())
            .collect()
    };

    let dots: Vec<Dot> = circles(&body[..split])
        .iter()
        .map(|c| {
            let style = attr(c, "style").unwrap_or_default();
            Dot {
                x: number(c, "cx"),
                y: number(c, "cy"),
                r: number(c, "r"),
                opacity: attr(c, "opacity").map_or(1.0, |v| v.parse().unwrap()),
                delay: style_value(&style, "animation-delay", "s"),
                dx: style_value(&style, "--dx", "px"),
                dy: style_value(&style, "--dy", "px"),
            }
        })
        .collect();

    let core: Vec<(Point, Ring)> = circles(&body[split..])
        .iter()
        .map(|c| {
            let fill = attr(c, "fill").expect("core circle has a fill");
            let rgb = u32::from_str_radix(fill.trim_start_matches('#'), 16).unwrap();
            let opacity: f32 = attr(c, "opacity").map_or(1.0, |v| v.parse().unwrap());
            let color = Color::from_rgb8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8);
            let point = Point::new(number(c, "cx"), number(c, "cy"));
            (
                point,
                Ring {
                    r: number(c, "r"),
                    color: Color {
                        a: opacity,
                        ..color
                    },
                },
            )
        })
        .collect();

    let last_delay = dots.iter().map(|d| d.delay).fold(0.0, f32::max);
    let rest_from = (last_delay + PULSE[3].0 * PERIOD).max(PULSE_CORE[3].0 * PERIOD);
    Symbol {
        rest_from,
        dots,
        centre: core[0].0,
        core: core.into_iter().map(|(_, ring)| ring).collect(),
    }
}

/// The value of `name="..."` in one tag.
fn attr(tag: &str, name: &str) -> Option<String> {
    let key = format!(" {name}=\"");
    let at = tag.find(&key)? + key.len();
    Some(tag[at..at + tag[at..].find('"')?].to_string())
}

fn number(tag: &str, name: &str) -> f32 {
    attr(tag, name)
        .and_then(|v| v.parse().ok())
        .unwrap_or_else(|| panic!("circle has no {name}"))
}

/// The value of `name:12.3unit` in a style attribute.
fn style_value(style: &str, name: &str, unit: &str) -> f32 {
    style
        .split(';')
        .find_map(|p| p.strip_prefix(name)?.strip_prefix(':'))
        .and_then(|v| v.trim().trim_end_matches(unit).parse().ok())
        .unwrap_or_else(|| panic!("dot style has no {name}"))
}

/// CSS `ease-in-out`, that is `cubic-bezier(0.42, 0, 0.58, 1)`.
fn ease_in_out(x: f32) -> f32 {
    const X1: f64 = 0.42;
    const X2: f64 = 0.58;
    if x <= 0.0 || x >= 1.0 {
        return x.clamp(0.0, 1.0);
    }
    let x = f64::from(x);
    // The curve's x and y for a parameter u (y1 = 0, y2 = 1).
    let bez = |u: f64, p1: f64, p2: f64| {
        3.0 * (1.0 - u) * (1.0 - u) * u * p1 + 3.0 * (1.0 - u) * u * u * p2 + u * u * u
    };
    // x grows with u, so halving the interval always finds u.
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..40 {
        let mid = (lo + hi) / 2.0;
        if bez(mid, X1, X2) < x {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    bez((lo + hi) / 2.0, 0.0, 1.0) as f32
}

/// Where in the loop (0 to 1) an animation is at `t` seconds, or `None`
/// while it still waits for its delay (then it shows its resting state).
fn progress(t: f32, delay: f32) -> Option<f32> {
    let local = t - delay;
    (local >= 0.0).then(|| (local / PERIOD).fract())
}

/// The keyframe step that holds `p`, and how far along it is, eased.
fn segment<T: Copy>(frames: &[(f32, T)], p: f32) -> (T, T, f32) {
    let i = frames
        .windows(2)
        .position(|w| p < w[1].0)
        .unwrap_or(frames.len() - 2);
    let (a, b) = (frames[i], frames[i + 1]);
    (a.1, b.1, ease_in_out((p - a.0) / (b.0 - a.0)))
}

fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}

/// The dot's share of its move and its scale at `t` seconds.
fn dot_pose(dot: &Dot, t: f32) -> (f32, f32) {
    let Some(p) = progress(t, dot.delay) else {
        return (0.0, 1.0);
    };
    let frames = PULSE.map(|(at, m, s)| (at, (m, s)));
    let ((m0, s0), (m1, s1), k) = segment(&frames, p);
    (lerp(m0, m1, k), lerp(s0, s1, k))
}

/// The core's scale at `t` seconds.
fn core_scale(t: f32) -> f32 {
    let Some(p) = progress(t, 0.0) else {
        return 1.0;
    };
    let (a, b, k) = segment(&PULSE_CORE, p);
    lerp(a, b, k)
}

/// Is the system's "Reduce motion" on? Read once at start-up with the
/// system's own tool (by its full path, never whatever `PATH` finds
/// first), to avoid a heavier dependency: the macOS setting (a missing key
/// means it was never turned on), or GNOME's "animations" switch. Windows
/// is not read yet: there the switch of "This computer" is the way.
pub fn reduce_motion() -> bool {
    let says = |tool: &str, args: &[&str], on: &str| {
        std::process::Command::new(tool)
            .args(args)
            .output()
            .is_ok_and(|out| {
                out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == on
            })
    };
    if cfg!(target_os = "macos") {
        says(
            "/usr/bin/defaults",
            &["read", "com.apple.universalaccess", "reduceMotion"],
            "1",
        )
    } else if cfg!(target_os = "linux") {
        says(
            "/usr/bin/gsettings",
            &["get", "org.gnome.desktop.interface", "enable-animations"],
            "false",
        )
    } else {
        false
    }
}

/// With reduced motion the mark does not move: it grows a little dimmer
/// and brighter again, once in this many seconds (D19),
pub const CALM_PERIOD: f32 = 6.0;
/// in this many steps a second,
const CALM_RATE: f64 = 4.0;
/// down to this share of its brightness.
const CALM_LEAST: f32 = 0.55;

/// The mark's brightness at `t` seconds with reduced motion: 1 at the
/// start of each turn, [`CALM_LEAST`] in the middle of it.
pub fn calm_brightness(t: f32) -> f32 {
    let turn = (t / CALM_PERIOD).fract() * std::f32::consts::TAU;
    CALM_LEAST + (1.0 - CALM_LEAST) * (0.5 + 0.5 * turn.cos())
}

/// The circles of the mark at `t` seconds, back to front: moving as on
/// the website, or with reduced motion (`calm`) each in its place and only
/// dimmer or brighter.
pub fn frame_at(t: f32, calm: bool) -> Vec<Disc> {
    let symbol = &*SYMBOL;
    let mut discs = at_rest();
    if calm {
        let brightness = calm_brightness(t);
        for disc in &mut discs {
            disc.opacity *= brightness;
        }
        return discs;
    }
    let scale = core_scale(t);
    let (dots, core) = discs.split_at_mut(symbol.dots.len());
    for (disc, dot) in dots.iter_mut().zip(&symbol.dots) {
        let (shift, scale) = dot_pose(dot, t);
        disc.x += shift * dot.dx;
        disc.y += shift * dot.dy;
        disc.r *= scale;
    }
    for disc in core {
        disc.r *= scale;
    }
    discs
}

/// What time the mark shows.
#[derive(Debug, Clone, Copy)]
pub enum Clock {
    /// Seconds since `start`: the mark moves.
    Running { start: Instant },
    /// Always this time, in seconds: the mark stands still.
    Still(f32),
    /// Reduced motion: nothing moves, the mark is slowly dimmer and
    /// brighter with the seconds since `start`.
    Calm { start: Instant },
}

/// The mark as a canvas program. `size` is the side of the 64-unit box in
/// logical pixels; `dots` is the colour of the dots (the site uses the
/// colour of the word next to it); the core keeps its own colours.
pub struct Mark {
    pub size: f32,
    pub dots: Color,
    pub clock: Clock,
}

pub fn mark<'a, Message: 'a>(size: f32, dots: Color, clock: Clock) -> Element<'a, Message> {
    iced::widget::canvas(Mark { size, dots, clock })
        .width(size)
        .height(size)
        .into()
}

/// Kept between frames by iced, one per mark on screen.
#[derive(Default)]
pub struct State {
    cache: Cache,
    /// Animation time of the last step reached, in seconds.
    now: f32,
    /// What the cache holds: time, colour and size.
    drawn: Cell<Option<(f32, [u8; 4], u32)>>,
}

impl<Message> canvas::Program<Message> for Mark {
    type State = State;

    fn update(
        &self,
        state: &mut State,
        event: &iced::Event,
        _bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Option<Action<Message>> {
        let iced::Event::Window(window::Event::RedrawRequested(now)) = event else {
            return None;
        };
        let start = match self.clock {
            Clock::Running { start } => start,
            Clock::Calm { start } => {
                // A few steps a second are enough for a slow change of
                // brightness.
                let step = (now.saturating_duration_since(start).as_secs_f64() * CALM_RATE).floor();
                state.now = (step / CALM_RATE % f64::from(CALM_PERIOD)) as f32;
                let next = Duration::from_secs_f64((step + 1.0) / CALM_RATE);
                return Some(Action::request_redraw_at(start + next));
            }
            Clock::Still(_) => return None,
        };
        // Time moves in whole steps from `start`, so redraws asked for by
        // the rest of the window (the scan line) between two steps reuse
        // the cached mark. Only this canvas's cache is rebuilt each step.
        let rate = steps_per_second(self.size);
        let step = (now.saturating_duration_since(start).as_secs_f64() * rate).floor();
        let t = fold(step / rate);
        state.now = t;
        // Late in each loop every dot rests: wait for the next loop then.
        let steps = rest_left(t).map_or(1.0, |left| (f64::from(left) * rate).ceil());
        // Ask a little after the step: while the scan line already redraws
        // the window 30 times a second, one of its redraws shows the new
        // step first and this request is replaced, so no redraw is added.
        let late = LATE.min(0.6 / rate);
        let next = Duration::from_secs_f64((step + steps) / rate + late);
        Some(Action::request_redraw_at(start + next))
    }

    fn draw(
        &self,
        state: &State,
        renderer: &Renderer,
        _theme: &Theme,
        bounds: Rectangle,
        _cursor: mouse::Cursor,
    ) -> Vec<Geometry> {
        let t = match self.clock {
            // At rest the picture is the same as at the start.
            Clock::Running { .. } if rest_left(state.now).is_some() => 0.0,
            Clock::Running { .. } => state.now,
            Clock::Still(t) => t,
            Clock::Calm { .. } => state.now,
        };
        let calm = matches!(self.clock, Clock::Calm { .. });
        let key = (t, self.dots.into_rgba8(), self.size.to_bits());
        if state.drawn.get() != Some(key) {
            state.cache.clear();
            state.drawn.set(Some(key));
        }
        let unit = bounds.width.min(bounds.height) / VIEW_BOX;
        let bleed = BLEED * unit;
        let area = Rectangle {
            x: -bleed,
            y: -bleed,
            width: bounds.width + 2.0 * bleed,
            height: bounds.height + 2.0 * bleed,
        };
        let geometry = state.cache.draw_with_bounds(renderer, area, |frame| {
            for disc in frame_at(t, calm) {
                let colour = disc.color.unwrap_or(self.dots);
                let colour = Color {
                    a: colour.a * disc.opacity,
                    ..colour
                };
                let centre = Point::new(disc.x * unit, disc.y * unit);
                frame.fill(&Path::circle(centre, disc.r * unit), colour);
            }
        });
        vec![geometry]
    }
}

/// When every dot and the core rest at `t` (a time from `fold`), the
/// seconds left until the next loop starts.
fn rest_left(t: f32) -> Option<f32> {
    let p = t % PERIOD;
    (p >= SYMBOL.rest_from).then_some(PERIOD - p)
}

/// Seconds since start, folded into the second loop so the number stays
/// small. Every delay is shorter than one loop, so from the second loop on
/// each loop looks the same.
fn fold(t: f64) -> f32 {
    let period = f64::from(PERIOD);
    if t < period {
        t as f32
    } else {
        (period + t % period) as f32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reduce_motion_stops_movement() {
        // Two moments of the calm mark: every circle in its place and of
        // its size, only dimmer or brighter.
        let (a, b) = (frame_at(0.0, true), frame_at(CALM_PERIOD / 2.0, true));
        assert_eq!(a.len(), b.len());
        let rest = at_rest();
        for ((a, b), rest) in a.iter().zip(&b).zip(&rest) {
            assert_eq!((a.x, a.y, a.r, a.color), (b.x, b.y, b.r, b.color));
            assert_eq!((a.x, a.y, a.r), (rest.x, rest.y, rest.r));
            assert!(b.opacity < a.opacity, "{} < {}", b.opacity, a.opacity);
            assert!((b.opacity - rest.opacity * CALM_LEAST).abs() < 1e-5);
        }
        // The same two moments of the moving mark: circles are elsewhere.
        let (a, b) = (frame_at(0.0, false), frame_at(0.6, false));
        assert!(
            a.iter()
                .zip(&b)
                .any(|(a, b)| (a.x, a.y, a.r) != (b.x, b.y, b.r))
        );
        // At the start the moving mark is the mark at rest.
        assert_eq!(a, rest);
        // Never dark: the mark stays readable.
        for step in 0..60 {
            let brightness = calm_brightness(step as f32 * 0.1);
            assert!((CALM_LEAST..=1.0).contains(&brightness), "{brightness}");
        }
    }

    #[test]
    fn reads_the_small_symbol() {
        let s = &*SYMBOL;
        assert_eq!(s.dots.len(), 89);
        assert_eq!(
            s.dots[0],
            Dot {
                x: 35.30,
                y: 36.31,
                r: 0.91,
                opacity: 0.95,
                delay: 0.33,
                dx: 0.85,
                dy: 1.11,
            }
        );
        assert!(s.dots.iter().all(|d| d.delay < PERIOD), "fold() needs this");
        assert_eq!(s.core.len(), 5);
        assert_eq!(s.centre, Point::new(32.0, 32.0));
        assert_eq!(s.core[4].r, 4.09);
        assert_eq!(s.core[4].color.a, 1.0);
    }

    #[test]
    fn keyframes_match_the_svg_style() {
        assert!(SVG.contains("animation:pulse 4.5s ease-in-out infinite"));
        assert!(SVG.contains(
            "@keyframes pulse{0%,32%,100%{transform:translate(0,0) scale(1)}\
             11%{transform:translate(var(--dx),var(--dy)) scale(1.6)}\
             22%{transform:translate(calc(var(--dx)*-.45),calc(var(--dy)*-.45)) scale(.85)}}"
        ));
        assert!(SVG.contains(
            "@keyframes pulse-core{0%,24%,100%{transform:scale(1)}\
             9%{transform:scale(1.25)}17%{transform:scale(.95)}}"
        ));
        assert!(SVG.contains("@media (prefers-reduced-motion: reduce)"));
    }

    #[test]
    fn ease_in_out_matches_css() {
        assert_eq!(ease_in_out(0.0), 0.0);
        assert!((ease_in_out(0.5) - 0.5).abs() < 1e-6);
        assert!((ease_in_out(1.0) - 1.0).abs() < 1e-6);
        // cubic-bezier(.42,0,.58,1) at x = 0.25 is about 0.1291.
        assert!((ease_in_out(0.25) - 0.1291).abs() < 1e-3);
    }

    #[test]
    fn poses_follow_the_keyframes() {
        let dot = SYMBOL.dots[0];
        // Before its delay the dot rests.
        assert_eq!(dot_pose(&dot, 0.2), (0.0, 1.0));
        // At 11 % of its loop it is at the top of its pulse.
        let (m, s) = dot_pose(&dot, dot.delay + 0.11 * PERIOD);
        assert!((m - 1.0).abs() < 1e-4 && (s - 1.6).abs() < 1e-4);
        let (m, s) = dot_pose(&dot, dot.delay + 0.22 * PERIOD);
        assert!((m + 0.45).abs() < 1e-4 && (s - 0.85).abs() < 1e-4);
        assert_eq!(dot_pose(&dot, dot.delay + 0.5 * PERIOD), (0.0, 1.0));
        assert!((core_scale(0.09 * PERIOD) - 1.25).abs() < 1e-4);
        assert!((core_scale(0.17 * PERIOD) - 0.95).abs() < 1e-4);
        assert_eq!(core_scale(0.6 * PERIOD), 1.0);
    }
}

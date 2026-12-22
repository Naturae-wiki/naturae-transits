//! The keyboard. iced 0.14 has no order of focus across buttons, so the
//! app keeps its own: the views name the actions a key can reach
//! ([`focusable`]) in the order they draw them, Tab and Shift-Tab walk
//! that list, a ring shows where the walk is, and Enter does what a click
//! there would do. When the ring goes to an action out of sight, the list
//! it is in scrolls to it ([`bring_into_view`]). The shortcuts are read here
//! too ([`shortcut`]).
//!
//! The list is the one of the last drawing of each window (the main
//! window, the panel), kept for the thread that draws: `view` has the app
//! only to read.

use std::cell::{Cell, RefCell};

use iced::advanced::widget::operation::{Outcome, Scrollable};
use iced::advanced::widget::{Id, Operation, operate};
use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::scrollable::{AbsoluteOffset, RelativeOffset};
use iced::widget::{container, operation, space, stack};
use iced::{Border, Fill, Rectangle, Task, Vector};

use crate::app::{Message, Screen};
use crate::style::Tokens;
use crate::view::El;

/// The scrolling part of the screens (a page of the wiki has its own).
pub const MAIN: &str = "main-scroll";
/// The scrolling part of the side bar.
pub const SIDE: &str = "side-scroll";
/// The container of the ring.
const RING: &str = "ring";
/// How much room is left around an action scrolled to.
const ROOM: f32 = 16.0;
/// One press of an arrow, and of Page Up and Page Down, in points.
const LINE: f32 = 60.0;
const PAGE: f32 = 420.0;

/// A move of the scrolling part of a screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    Top,
    End,
}

/// Moves the scrolling part `id`.
pub fn scroll<T: 'static>(id: &'static str, how: Scroll) -> Task<T> {
    let by = |y| operation::scroll_by(id, AbsoluteOffset { x: 0.0, y });
    match how {
        Scroll::LineUp => by(-LINE),
        Scroll::LineDown => by(LINE),
        Scroll::PageUp => by(-PAGE),
        Scroll::PageDown => by(PAGE),
        Scroll::Top => operation::snap_to(id, RelativeOffset { x: 0.0, y: 0.0 }),
        Scroll::End => operation::snap_to(id, RelativeOffset { x: 0.0, y: 1.0 }),
    }
}

/// What a key asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shortcut {
    /// Cmd/Ctrl-1 to 4: a computing screen; Cmd/Ctrl-comma: This computer.
    Screen(Screen),
    /// Space: Pause or Resume.
    Pause,
    /// Esc: closes the panel; in the window, takes the ring away.
    Escape,
    /// Tab and Shift-Tab: the ring, forward and back.
    Next,
    Previous,
    /// Enter: the action in the ring.
    Activate,
    /// The arrows, Page Up, Page Down, Home and End.
    Scroll(Scroll),
}

/// The shortcut of a key no field took, if it is one.
pub fn shortcut(key: &Key, modifiers: Modifiers) -> Option<Shortcut> {
    if modifiers.alt() {
        return None;
    }
    if modifiers.command() {
        return match key.as_ref() {
            Key::Character("1") => Some(Shortcut::Screen(Screen::Now)),
            Key::Character("2") => Some(Shortcut::Screen(Screen::Stars)),
            Key::Character("3") => Some(Shortcut::Screen(Screen::Signals)),
            Key::Character("4") | Key::Character(",") => Some(Shortcut::Screen(Screen::Computer)),
            _ => None,
        };
    }
    if modifiers.control() || modifiers.logo() {
        return None;
    }
    match key.as_ref() {
        Key::Named(Named::Tab) if modifiers.shift() => Some(Shortcut::Previous),
        Key::Named(Named::Tab) => Some(Shortcut::Next),
        _ if modifiers.shift() => None,
        Key::Named(Named::Space) => Some(Shortcut::Pause),
        Key::Named(Named::Escape) => Some(Shortcut::Escape),
        Key::Named(Named::Enter) => Some(Shortcut::Activate),
        Key::Named(Named::ArrowUp) => Some(Shortcut::Scroll(Scroll::LineUp)),
        Key::Named(Named::ArrowDown) => Some(Shortcut::Scroll(Scroll::LineDown)),
        Key::Named(Named::PageUp) => Some(Shortcut::Scroll(Scroll::PageUp)),
        Key::Named(Named::PageDown) => Some(Shortcut::Scroll(Scroll::PageDown)),
        Key::Named(Named::Home) => Some(Shortcut::Scroll(Scroll::Top)),
        Key::Named(Named::End) => Some(Shortcut::Scroll(Scroll::End)),
        _ => None,
    }
}

/// The place after `at` among `count` actions, forward or back, going
/// round; from nowhere, the first or the last. `None` with no action.
pub fn step(at: Option<usize>, count: usize, forward: bool) -> Option<usize> {
    if count == 0 {
        return None;
    }
    Some(match (at, forward) {
        (None, true) => 0,
        (None, false) => count - 1,
        (Some(at), true) => (at + 1) % count,
        (Some(at), false) => (at.min(count) + count - 1) % count,
    })
}

#[derive(Default)]
struct Ring {
    /// Where the ring is, as the app said when the drawing began.
    at: Option<usize>,
    actions: Vec<Message>,
}

thread_local! {
    /// The main window's actions, and the panel's.
    static RINGS: RefCell<[Ring; 2]> = RefCell::default();
    /// Which of the two is being drawn.
    static PANEL: Cell<bool> = const { Cell::new(false) };
}

/// A window's drawing begins: its list is empty again, and the ring is
/// at `at`.
pub fn begin(panel: bool, at: Option<usize>) {
    PANEL.set(panel);
    RINGS.with_borrow_mut(|rings| {
        rings[usize::from(panel)] = Ring {
            at,
            actions: Vec::new(),
        };
    });
}

/// How many actions the last drawing of a window named.
pub fn count(panel: bool) -> usize {
    RINGS.with_borrow(|rings| rings[usize::from(panel)].actions.len())
}

/// The action at `at` in the last drawing of a window.
pub fn action(panel: bool, at: usize) -> Option<Message> {
    RINGS.with_borrow(|rings| rings[usize::from(panel)].actions.get(at).cloned())
}

/// Names `content` (a button that sends `message`) as the next action a
/// key can reach, and draws the ring on it when it is its turn. `radius`
/// is the button's own.
pub fn focusable<'a>(
    message: Message,
    radius: f32,
    t: &'static Tokens,
    content: impl Into<El<'a>>,
) -> El<'a> {
    let ringed = RINGS.with_borrow_mut(|rings| {
        let ring = &mut rings[usize::from(PANEL.get())];
        ring.actions.push(message);
        ring.at == Some(ring.actions.len() - 1)
    });
    let content = content.into();
    if !ringed {
        return content;
    }
    // Over the button, at its size: the layout does not move.
    stack![
        content,
        container(space())
            .id(RING)
            .width(Fill)
            .height(Fill)
            .style(move |_| container::Style {
                border: Border {
                    color: t.blue,
                    width: 2.0,
                    radius: radius.into(),
                },
                ..container::Style::default()
            })
    ]
    .into()
}

/// Looks for the ring and for the scrolling part it is in.
#[derive(Default)]
struct FindRing {
    /// The scrolling part being gone through, and the one whose content
    /// comes next: its name, how far it may show and how far it is.
    inside: Option<Part>,
    entering: Option<Part>,
    found: Option<(Id, f32)>,
}

#[derive(Clone)]
struct Part {
    id: Option<Id>,
    height: f32,
    content_top: f32,
    offset: f32,
}

/// Where a part `height` high at `offset` must go to show what is between
/// `top` and `bottom` of its content; `None` when it is in sight.
fn offset_for(top: f32, bottom: f32, height: f32, offset: f32) -> Option<f32> {
    if top < offset + ROOM {
        let to = (top - ROOM).max(0.0);
        (to != offset).then_some(to)
    } else if bottom > offset + height - ROOM {
        // What is higher than the part is shown from its top.
        Some((bottom - height + ROOM).min(top - ROOM).max(0.0))
    } else {
        None
    }
}

impl Operation<(Id, f32)> for FindRing {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<(Id, f32)>)) {
        let outer = self.inside.clone();
        if let Some(part) = self.entering.take() {
            self.inside = Some(part);
        }
        operate(self);
        self.inside = outer;
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id == Some(&Id::new(RING))
            && let Some(Part {
                id: Some(part),
                height,
                content_top,
                offset,
            }) = &self.inside
        {
            let top = bounds.y - content_top;
            self.found =
                offset_for(top, top + bounds.height, *height, *offset).map(|to| (part.clone(), to));
        }
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        _state: &mut dyn Scrollable,
    ) {
        self.entering = Some(Part {
            id: id.cloned(),
            height: bounds.height,
            content_top: content.y,
            offset: translation.y,
        });
    }

    fn finish(&self) -> Outcome<(Id, f32)> {
        match &self.found {
            Some(found) => Outcome::Some(found.clone()),
            None => Outcome::None,
        }
    }
}

/// Finds the part to scroll and where to, when the ring is out of sight.
pub fn find_ring() -> impl Operation<(Id, f32)> {
    FindRing::default()
}

/// Scrolls the part the ring is in, when the ring is out of its sight.
pub fn bring_into_view<T: Send + 'static>() -> Task<T> {
    operate(find_ring()).then(|(id, y)| {
        operation::scroll_to(
            id,
            AbsoluteOffset {
                x: None,
                y: Some(y),
            },
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(c: &str) -> Key {
        Key::Character(c.into())
    }

    #[test]
    fn the_shortcuts_of_the_plan() {
        let cmd = Modifiers::COMMAND;
        for (c, screen) in [
            ("1", Screen::Now),
            ("2", Screen::Stars),
            ("3", Screen::Signals),
            ("4", Screen::Computer),
            (",", Screen::Computer),
        ] {
            assert_eq!(shortcut(&key(c), cmd), Some(Shortcut::Screen(screen)));
            // A digit alone is a digit.
            assert_eq!(shortcut(&key(c), Modifiers::empty()), None);
        }
        let plain = |named| shortcut(&Key::Named(named), Modifiers::empty());
        assert_eq!(plain(Named::Space), Some(Shortcut::Pause));
        assert_eq!(plain(Named::Escape), Some(Shortcut::Escape));
        assert_eq!(plain(Named::Enter), Some(Shortcut::Activate));
        assert_eq!(plain(Named::Tab), Some(Shortcut::Next));
        assert_eq!(
            shortcut(&Key::Named(Named::Tab), Modifiers::SHIFT),
            Some(Shortcut::Previous)
        );
        // Cmd-Space and Alt-Tab are the system's.
        assert_eq!(shortcut(&Key::Named(Named::Space), cmd), None);
        assert_eq!(shortcut(&Key::Named(Named::Tab), Modifiers::ALT), None);
    }

    #[test]
    fn an_action_out_of_sight_is_scrolled_to() {
        // In sight: nothing moves.
        assert_eq!(offset_for(100.0, 140.0, 500.0, 0.0), None);
        // Below, above, and at the very top.
        assert_eq!(offset_for(600.0, 640.0, 500.0, 0.0), Some(156.0));
        assert_eq!(offset_for(100.0, 140.0, 500.0, 300.0), Some(84.0));
        assert_eq!(offset_for(4.0, 40.0, 500.0, 300.0), Some(0.0));
        assert_eq!(offset_for(4.0, 40.0, 500.0, 0.0), None);
        // Higher than the part: from its top.
        assert_eq!(offset_for(600.0, 1400.0, 500.0, 0.0), Some(584.0));
    }

    #[test]
    fn the_ring_goes_round() {
        assert_eq!(step(None, 0, true), None);
        assert_eq!(step(None, 3, true), Some(0));
        assert_eq!(step(None, 3, false), Some(2));
        assert_eq!(step(Some(2), 3, true), Some(0));
        assert_eq!(step(Some(0), 3, false), Some(2));
        // A list that became shorter.
        assert_eq!(step(Some(7), 3, false), Some(2));
        assert_eq!(step(Some(7), 3, true), Some(2));
    }
}

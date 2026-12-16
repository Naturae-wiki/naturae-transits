//! The keyboard. iced 0.14 has no order of focus across buttons, so the
//! app keeps its own: the views name the actions a key can reach
//! ([`focusable`]) in the order they draw them, Tab and Shift-Tab walk
//! that list, a ring shows where the walk is, and Enter does what a click
//! there would do. The shortcuts are read here too ([`shortcut`]).
//!
//! The list is the one of the last drawing of each window (the main
//! window, the panel), kept for the thread that draws: `view` has the app
//! only to read.

use std::cell::{Cell, RefCell};

use iced::keyboard::{Key, Modifiers, key::Named};
use iced::widget::{container, space, stack};
use iced::{Border, Fill};

use crate::app::{Message, Screen};
use crate::style::Tokens;
use crate::view::El;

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

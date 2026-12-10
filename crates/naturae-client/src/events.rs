//! What the work loop tells its front end, as typed events. The command
//! line prints each event's [`Event::line`]; the desktop app turns the same
//! events into screens.

/// One thing the work loop did or saw.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A line with no event of its own, printed as is.
    Note(String),
}

impl Event {
    /// The line the command line prints for this event, if any.
    pub fn line(&self) -> Option<String> {
        match self {
            Event::Note(line) => Some(line.clone()),
        }
    }
}

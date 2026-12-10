//! The wiki in the window: the Read screens beside the computing ones.
//!
//! This module holds where the person is: which of the two groups of the
//! side bar (reading or computing), and the place among the Read screens,
//! with a history to go back and forward in. [`view`] draws the screens.

pub mod view;

/// The two groups of the side bar (plan, decision W12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// The wiki: Home, Search, Saved.
    Read,
    /// The volunteer computing: Now, My stars, Signals, This computer.
    Compute,
}

impl Group {
    /// The name the settings file keeps.
    pub fn key(self) -> &'static str {
        match self {
            Group::Read => "read",
            Group::Compute => "compute",
        }
    }

    pub fn from_key(key: &str) -> Option<Self> {
        match key {
            "read" => Some(Group::Read),
            "compute" => Some(Group::Compute),
            _ => None,
        }
    }
}

/// The group the window opens on: the one used last; at the first run,
/// reading if this computer is not connected and computing if it is.
pub fn opening_group(last: Option<Group>, linked: bool) -> Group {
    last.unwrap_or(if linked { Group::Compute } else { Group::Read })
}

/// A place among the Read screens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Place {
    /// The subjects and the most read pages.
    Home,
    /// One subject, by its slug: its areas and pages.
    Subject(String),
    Search,
    Saved,
}

impl Place {
    /// The entries of the side bar, in order.
    pub const LISTED: [Place; 3] = [Place::Home, Place::Search, Place::Saved];

    /// The entry of the side bar a place belongs to: a subject is reached
    /// from Home.
    pub fn entry(&self) -> Place {
        match self {
            Place::Subject(_) => Place::Home,
            other => other.clone(),
        }
    }
}

/// The most places kept to go back to.
const HISTORY_CAP: usize = 100;

/// Where the person has been among the Read screens, to go back and
/// forward (the buttons, and Cmd/Ctrl-[ and ]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct History {
    places: Vec<Place>,
    at: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            places: vec![Place::Home],
            at: 0,
        }
    }
}

impl History {
    pub fn current(&self) -> &Place {
        &self.places[self.at]
    }

    /// Goes to `place`; what was ahead is forgotten. Going where one
    /// already is adds nothing.
    pub fn go(&mut self, place: Place) {
        if *self.current() == place {
            return;
        }
        self.places.truncate(self.at + 1);
        self.places.push(place);
        if self.places.len() > HISTORY_CAP {
            let extra = self.places.len() - HISTORY_CAP;
            self.places.drain(..extra);
        }
        self.at = self.places.len() - 1;
    }

    pub fn can_back(&self) -> bool {
        self.at > 0
    }

    pub fn can_forward(&self) -> bool {
        self.at + 1 < self.places.len()
    }

    /// One place back; `false` when there is none.
    pub fn back(&mut self) -> bool {
        let can = self.can_back();
        if can {
            self.at -= 1;
        }
        can
    }

    /// One place forward; `false` when there is none.
    pub fn forward(&mut self) -> bool {
        let can = self.can_forward();
        if can {
            self.at += 1;
        }
        can
    }
}

/// What the Read screens hold.
#[derive(Debug, Clone, Default)]
pub struct Reading {
    pub history: History,
}

/// What happens on the Read screens.
#[derive(Debug, Clone)]
pub enum Msg {
    /// A click on an entry of the side bar or on a subject.
    Go(Place),
    Back,
    Forward,
}

//! When to work (plan, Task 10 and D17): on battery, warm, in use, or
//! outside the chosen hours the app pauses by itself, and goes on by
//! itself when that is over. Everything here is pure: the computer's
//! state comes in as a [`Machine`] (read by `platform::machine`, or made
//! up by a test), the time as a local date and time.
//!
//! A reading the system does not give is `None`, and a rule whose reading
//! is `None` never pauses: the screen says that it is not known.

use time::OffsetDateTime;

use crate::settings::Settings;

/// Why the app paused by itself. When several hold, the first of
/// [`PauseReason::ORDER`] is the one said.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PauseReason {
    OnBattery,
    TooWarm,
    /// Someone is using the computer ("only when idle").
    NotIdle,
    OutsideHours,
}

impl PauseReason {
    /// The fixed order in which reasons win.
    pub const ORDER: [PauseReason; 4] = [
        PauseReason::OnBattery,
        PauseReason::TooWarm,
        PauseReason::NotIdle,
        PauseReason::OutsideHours,
    ];
}

/// How warm the system says it is (the four states of macOS).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Thermal {
    Nominal,
    Fair,
    Serious,
    Critical,
}

/// What the rules need to know of the computer, as far as the system
/// tells it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Machine {
    pub on_battery: Option<bool>,
    pub thermal: Option<Thermal>,
    /// Seconds since a key or the mouse was last used.
    pub idle_seconds: Option<u64>,
}

/// Whether `minute` of the day is inside the hours `from`..`to` (minutes
/// after midnight; `to` earlier than `from` goes over midnight; the same
/// time twice is the whole day).
pub fn within(from: u16, to: u16, minute: u16) -> bool {
    if from <= to {
        from == to || (from..to).contains(&minute)
    } else {
        minute >= from || minute < to
    }
}

/// Every reason to pause that holds at `now` (local time), in
/// [`PauseReason::ORDER`].
pub fn holding(settings: &Settings, machine: &Machine, now: OffsetDateTime) -> Vec<PauseReason> {
    let rules = &settings.rules;
    let minute = u16::from(now.hour()) * 60 + u16::from(now.minute());
    let holds = |reason| match reason {
        PauseReason::OnBattery => rules.pause_on_battery && machine.on_battery == Some(true),
        PauseReason::TooWarm => {
            rules.pause_when_warm && machine.thermal.is_some_and(|t| t >= Thermal::Serious)
        }
        PauseReason::NotIdle => match (rules.only_when_idle_minutes, machine.idle_seconds) {
            (Some(minutes), Some(idle)) => idle < u64::from(minutes) * 60,
            _ => false,
        },
        PauseReason::OutsideHours => rules
            .only_between
            .is_some_and(|(from, to)| !within(from, to, minute)),
    };
    PauseReason::ORDER
        .into_iter()
        .filter(|r| holds(*r))
        .collect()
}

/// The reason to pause at `now` (local time), if any: the first that
/// holds.
pub fn evaluate(
    settings: &Settings,
    machine: &Machine,
    now: OffsetDateTime,
) -> Option<PauseReason> {
    holding(settings, machine, now).into_iter().next()
}

/// The rules the person's Resume set aside: each until its own state
/// changes (the charger comes back, the hours begin), after which the
/// rule counts again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Overrides(Vec<PauseReason>);

impl Overrides {
    /// Resume was pressed while `holding` held.
    pub fn resume(&mut self, holding: &[PauseReason]) {
        self.0 = holding.to_vec();
    }

    /// The reason to pause among `holding`, without those set aside. A
    /// rule that no longer holds is no longer set aside.
    pub fn first(&mut self, holding: &[PauseReason]) -> Option<PauseReason> {
        self.0.retain(|r| holding.contains(r));
        holding.iter().copied().find(|r| !self.0.contains(r))
    }
}

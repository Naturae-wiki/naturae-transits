//! The rules of when to work (plan, Task 10): each alone, together, the
//! hours over midnight, readings the system does not give, and Resume.
//! The computer is made up and so is the clock; the one test that reads
//! this computer is ignored, changes nothing, and prints what it read.

use naturae_app::model::{Model, RuleAction, Status};
use naturae_app::platform::machine;
use naturae_app::rules::{self, Machine, Overrides, PauseReason, Thermal};
use naturae_app::settings::{Rules, Settings};
use naturae_app::{text, tray};
use naturae_client::work::Summary;
use time::macros::datetime;
use time::{OffsetDateTime, UtcOffset};

const NOON: OffsetDateTime = datetime!(2026-03-01 12:00 UTC);

fn settings(rules: Rules) -> Settings {
    let mut settings = Settings::default();
    settings.rules = rules;
    settings
}

/// No rule at all.
const OFF: Rules = Rules {
    pause_on_battery: false,
    pause_when_warm: false,
    only_when_idle_minutes: None,
    only_between: None,
};

/// A computer plugged in, cool, and left alone for an hour.
const QUIET: Machine = Machine {
    on_battery: Some(false),
    thermal: Some(Thermal::Nominal),
    idle_seconds: Some(3600),
};

#[test]
fn each_rule_alone() {
    let defaults = Settings::default();
    assert_eq!(rules::evaluate(&defaults, &QUIET, NOON), None);

    // Battery.
    let unplugged = Machine {
        on_battery: Some(true),
        ..QUIET
    };
    assert_eq!(
        rules::evaluate(&defaults, &unplugged, NOON),
        Some(PauseReason::OnBattery)
    );
    assert_eq!(rules::evaluate(&settings(OFF), &unplugged, NOON), None);

    // Warmth: from "serious" on (D17), not before.
    for (thermal, pauses) in [
        (Thermal::Nominal, false),
        (Thermal::Fair, false),
        (Thermal::Serious, true),
        (Thermal::Critical, true),
    ] {
        let machine = Machine {
            thermal: Some(thermal),
            ..QUIET
        };
        assert_eq!(
            rules::evaluate(&defaults, &machine, NOON),
            pauses.then_some(PauseReason::TooWarm),
            "{thermal:?}"
        );
        assert_eq!(rules::evaluate(&settings(OFF), &machine, NOON), None);
    }

    // Idle: off by default; with ten minutes, work from the tenth on.
    let idle = settings(Rules {
        only_when_idle_minutes: Some(10),
        ..OFF
    });
    for (seconds, pauses) in [(0, true), (599, true), (600, false), (86_400, false)] {
        let machine = Machine {
            idle_seconds: Some(seconds),
            ..QUIET
        };
        assert_eq!(
            rules::evaluate(&idle, &machine, NOON),
            pauses.then_some(PauseReason::NotIdle),
            "{seconds} s"
        );
        assert_eq!(rules::evaluate(&defaults, &machine, NOON), None);
    }

    // Hours: 09:00 to 17:00, the end not included.
    let hours = settings(Rules {
        only_between: Some((9 * 60, 17 * 60)),
        ..OFF
    });
    for (now, pauses) in [
        (datetime!(2026-03-01 08:59 UTC), true),
        (datetime!(2026-03-01 09:00 UTC), false),
        (datetime!(2026-03-01 16:59 UTC), false),
        (datetime!(2026-03-01 17:00 UTC), true),
    ] {
        assert_eq!(
            rules::evaluate(&hours, &QUIET, now),
            pauses.then_some(PauseReason::OutsideHours),
            "{now}"
        );
    }
}

#[test]
fn the_hours_are_those_of_the_time_given() {
    // 23:30 in Rome is 22:30 UTC: the rule reads the local time it is given.
    let hours = settings(Rules {
        only_between: Some((23 * 60, 24 * 60 - 1)),
        ..OFF
    });
    let utc = datetime!(2026-03-01 22:30 UTC);
    assert_eq!(
        rules::evaluate(&hours, &QUIET, utc),
        Some(PauseReason::OutsideHours)
    );
    let rome = utc.to_offset(UtcOffset::from_hms(1, 0, 0).unwrap());
    assert_eq!(rules::evaluate(&hours, &QUIET, rome), None);
}

#[test]
fn a_time_window_across_midnight() {
    let night = settings(Rules {
        only_between: Some((22 * 60, 7 * 60)),
        ..OFF
    });
    for (now, works) in [
        (datetime!(2026-03-01 21:59 UTC), false),
        (datetime!(2026-03-01 22:00 UTC), true),
        (datetime!(2026-03-01 23:59 UTC), true),
        (datetime!(2026-03-02 00:00 UTC), true),
        (datetime!(2026-03-02 06:59 UTC), true),
        (datetime!(2026-03-02 07:00 UTC), false),
        (datetime!(2026-03-02 12:00 UTC), false),
    ] {
        assert_eq!(
            rules::evaluate(&night, &QUIET, now),
            (!works).then_some(PauseReason::OutsideHours),
            "{now}"
        );
    }
    assert!(rules::within(22 * 60, 7 * 60, 0));
    assert!(!rules::within(22 * 60, 7 * 60, 7 * 60));
    // The same time twice is the whole day, never no time at all.
    assert!(rules::within(8 * 60, 8 * 60, 0));
    assert!(rules::within(8 * 60, 8 * 60, 8 * 60));
}

#[test]
fn rules_together_the_first_reason_wins_in_a_fixed_order() {
    let all = settings(Rules {
        pause_on_battery: true,
        pause_when_warm: true,
        only_when_idle_minutes: Some(5),
        only_between: Some((22 * 60, 7 * 60)),
    });
    let mut machine = Machine {
        on_battery: Some(true),
        thermal: Some(Thermal::Critical),
        idle_seconds: Some(0),
    };
    assert_eq!(
        rules::holding(&all, &machine, NOON),
        PauseReason::ORDER.to_vec()
    );
    assert_eq!(
        PauseReason::ORDER,
        [
            PauseReason::OnBattery,
            PauseReason::TooWarm,
            PauseReason::NotIdle,
            PauseReason::OutsideHours
        ]
    );
    assert_eq!(
        rules::evaluate(&all, &machine, NOON),
        Some(PauseReason::OnBattery)
    );
    machine.on_battery = Some(false);
    assert_eq!(
        rules::evaluate(&all, &machine, NOON),
        Some(PauseReason::TooWarm)
    );
    machine.thermal = Some(Thermal::Fair);
    assert_eq!(
        rules::evaluate(&all, &machine, NOON),
        Some(PauseReason::NotIdle)
    );
    machine.idle_seconds = Some(300);
    assert_eq!(
        rules::evaluate(&all, &machine, NOON),
        Some(PauseReason::OutsideHours)
    );
    assert_eq!(
        rules::evaluate(&all, &machine, datetime!(2026-03-01 23:00 UTC)),
        None
    );
}

#[test]
fn unknown_readings_never_pause_and_are_shown_as_unknown() {
    let all = settings(Rules {
        pause_on_battery: true,
        pause_when_warm: true,
        only_when_idle_minutes: Some(5),
        only_between: None,
    });
    let unknown = Machine::default();
    assert_eq!(
        unknown,
        Machine {
            on_battery: None,
            thermal: None,
            idle_seconds: None
        }
    );
    assert_eq!(rules::holding(&all, &unknown, NOON), Vec::new());

    // Said on the screen, each in its own row.
    use text::computer as c;
    assert!(c::battery_now(None).contains("does not tell"));
    assert!(c::warm_now(None).contains("does not tell"));
    assert!(c::idle_now(None).contains("cannot work here"));
    assert!(c::battery_now(Some(true)).contains("on battery now"));
    assert!(c::battery_now(Some(false)).contains("plugged in"));
    assert!(c::warm_now(Some(Thermal::Nominal)).contains("normal"));
    assert!(c::warm_now(Some(Thermal::Serious)).contains("warm"));
    assert!(!c::idle_now(Some(0)).contains("cannot"));
}

#[test]
fn resume_overrides_a_rule_until_that_rules_state_changes() {
    use PauseReason::{NotIdle, OnBattery};
    let mut set_aside = Overrides::default();
    assert_eq!(set_aside.first(&[OnBattery]), Some(OnBattery));
    // Resume on battery: the work goes on, check after check.
    set_aside.resume(&[OnBattery]);
    assert_eq!(set_aside.first(&[OnBattery]), None);
    assert_eq!(set_aside.first(&[OnBattery]), None);
    // Another rule that starts to hold is not set aside.
    assert_eq!(set_aside.first(&[OnBattery, NotIdle]), Some(NotIdle));
    assert_eq!(set_aside.first(&[OnBattery]), None);
    // Plugged in: the rule's state changed, so it counts again...
    assert_eq!(set_aside.first(&[]), None);
    // ...the next time the charger is pulled.
    assert_eq!(set_aside.first(&[OnBattery]), Some(OnBattery));
}

// ------------------------------------------------------------- the model

fn working() -> Model {
    let mut model = Model::new(NOON, UtcOffset::UTC, false);
    model.started(NOON);
    model
}

#[test]
fn a_rule_pause_is_a_pause_that_ends_by_itself() {
    let battery = PauseReason::OnBattery;
    let mut model = working();
    assert_eq!(model.rule_action(None), RuleAction::None);
    assert_eq!(model.rule_action(Some(battery)), RuleAction::Stop(battery));
    // The same stop as the person's: after the star in hand.
    model.rule_asked(battery);
    assert_eq!(model.status, Status::Pausing);
    assert_eq!(model.rule_action(Some(battery)), RuleAction::None);
    model.loop_ended(&Ok(Summary::default()));
    assert_eq!(model.status, Status::Rule(battery));
    assert!(!model.status.is_running());

    // Said as a pause, with its reason; Resume is offered, in the icon's
    // menu too, and the icon is still.
    assert_eq!(text::pill(&model.status), "Paused: on battery");
    assert!(text::status_line(&model).contains("plugged in"));
    assert_eq!(text::action(&model.status), Some("Resume"));
    assert_eq!(tray::lines(&model).toggle, Some("Resume"));
    assert_eq!(tray::lines(&model).status, "Paused: on battery");
    assert_eq!(tray::look(&model.status), tray::Look::Still);

    // Still on battery: nothing. Another reason: said. None: go on.
    assert_eq!(model.rule_action(Some(battery)), RuleAction::None);
    assert_eq!(
        model.rule_action(Some(PauseReason::TooWarm)),
        RuleAction::Say(PauseReason::TooWarm)
    );
    assert_eq!(model.rule_action(None), RuleAction::Start);

    // Before any claim: a start while the rule holds is the pause.
    let mut model = working();
    model.rule_holds(PauseReason::OutsideHours);
    assert_eq!(model.status, Status::Rule(PauseReason::OutsideHours));
    assert_eq!(text::pill(&model.status), "Paused: outside hours");
    assert_eq!(
        text::pill(&Status::Rule(PauseReason::NotIdle)),
        "Paused: not idle"
    );
    assert_eq!(
        text::pill(&Status::Rule(PauseReason::TooWarm)),
        "Paused: too warm"
    );
}

#[test]
fn the_persons_pause_wins_over_a_rule_and_a_rule_over_the_daily_limit() {
    let mut model = working();
    model.rule_asked(PauseReason::OnBattery);
    model.pause_asked();
    model.loop_ended(&Ok(Summary::default()));
    assert_eq!(model.status, Status::Paused);
    // Paused by the person: no rule starts or stops anything.
    assert_eq!(model.rule_action(None), RuleAction::None);
    assert_eq!(
        model.rule_action(Some(PauseReason::OnBattery)),
        RuleAction::None
    );

    let mut model = working();
    model.limit_asked(500);
    model.rule_asked(PauseReason::TooWarm);
    model.loop_ended(&Ok(Summary::default()));
    assert_eq!(model.status, Status::Rule(PauseReason::TooWarm));
}

// --------------------------------------------------------- this computer

#[test]
fn the_power_supplies_of_linux_are_read_from_their_files() {
    let dir = std::env::temp_dir().join(format!("naturae-app-rules-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let supply = |name: &str, files: &[(&str, &str)]| {
        let at = dir.join(name);
        std::fs::create_dir_all(&at).unwrap();
        for (file, value) in files {
            std::fs::write(at.join(file), format!("{value}\n")).unwrap();
        }
    };
    // No such folder: not known.
    assert_eq!(machine::power_supplies(&dir), None);
    // A desktop: no battery, so not on battery.
    std::fs::create_dir_all(&dir).unwrap();
    assert_eq!(machine::power_supplies(&dir), Some(false));
    // A laptop off the charger.
    supply("AC", &[("type", "Mains"), ("online", "0")]);
    supply("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
    assert_eq!(machine::power_supplies(&dir), Some(true));
    // The battery of a mouse is not this computer's.
    supply(
        "hidpp_battery_0",
        &[
            ("type", "Battery"),
            ("scope", "Device"),
            ("status", "Discharging"),
        ],
    );
    supply("BAT0", &[("type", "Battery"), ("status", "Charging")]);
    assert_eq!(machine::power_supplies(&dir), Some(false));
    // On the charger, whatever the battery says.
    supply("AC", &[("type", "Mains"), ("online", "1")]);
    supply("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
    assert_eq!(machine::power_supplies(&dir), Some(false));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Manual check: `cargo test -p naturae-app --test rules -- --ignored
/// --nocapture`, once plugged in and once on battery, and compare with
/// what the system's own menu says. Reads only; changes nothing.
#[test]
#[ignore = "reads this computer's battery, warmth and idle time: run by hand"]
fn this_computer_is_read() {
    let machine = machine::read();
    println!("on battery: {:?}", machine.on_battery);
    println!("thermal state: {:?}", machine.thermal);
    println!("idle seconds: {:?}", machine.idle_seconds);
    #[cfg(target_os = "macos")]
    {
        assert!(machine.on_battery.is_some());
        assert!(machine.thermal.is_some());
        assert!(machine.idle_seconds.is_some());
    }
}

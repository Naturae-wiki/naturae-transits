//! The background job: one call that runs the loop for a while and returns.
//!
//! Android's WorkManager worker (Kotlin) and iOS's `BGProcessingTask`
//! (Swift) call it, through the same UniFFI bindings as the module, from a
//! thread of their own when the system says the phone is charging and on
//! an unmetered network. What the job may use is what the volunteer chose
//! on the screen, saved by the app in `background.json`.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{Compute, Config, Ended, MobileError, Share, lock};

/// What the volunteer allows the background job, from the screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, uniffi::Record)]
#[serde(rename_all = "camelCase")]
pub struct BackgroundPrefs {
    /// Search in the background at all.
    pub enabled: bool,
    /// Stars searched at once.
    pub jobs: u32,
    /// Download rate cap, megabits per second.
    pub max_mbps: Option<f64>,
    /// Most bytes downloaded per day (UTC), screen and background together.
    pub daily_bytes: Option<u64>,
}

impl Default for BackgroundPrefs {
    fn default() -> Self {
        Self {
            enabled: false,
            jobs: 1,
            max_mbps: Some(20.0),
            daily_bytes: Some(100_000_000),
        }
    }
}

const PREFS: &str = "background.json";

pub(crate) fn read_prefs(app_dir: &Path) -> BackgroundPrefs {
    std::fs::read(app_dir.join(PREFS))
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(crate) fn write_prefs(app_dir: &Path, prefs: &BackgroundPrefs) -> anyhow::Result<()> {
    naturae_client::work::write_atomic(app_dir, PREFS, &serde_json::to_vec(prefs)?)
}

/// How a background run went, as the job reports it to the system.
#[derive(Debug, Clone, Copy, PartialEq, Eq, uniffi::Enum)]
pub enum BackgroundOutcome {
    /// It ran, and ended for an ordinary reason (time, no star, budget).
    Done = 0,
    /// Nothing to do: switched off, not linked, or another run is going.
    Skipped = 1,
    /// It failed in a way worth trying again later (network, site).
    Retry = 2,
    /// It cannot work until the volunteer acts (update, link again, not
    /// in the test, blocked).
    NeedsVolunteer = 3,
}

/// Runs the loop for at most `max_seconds` under the saved preferences,
/// and returns once it has ended. Blocks: call it from a background
/// thread only.
#[uniffi::export]
pub fn run_in_background(app_dir: String, max_seconds: u64) -> BackgroundOutcome {
    let compute = match Compute::shared(Config {
        app_dir,
        server: None,
        bucket: None,
    }) {
        Ok(compute) => compute,
        Err(_) => return BackgroundOutcome::Retry,
    };
    let prefs = compute.background();
    if !prefs.enabled {
        return BackgroundOutcome::Skipped;
    }
    let share = Share {
        jobs: prefs.jobs,
        max_mbps: prefs.max_mbps,
        max_seconds: Some(max_seconds),
        max_stars: None,
        daily_bytes: prefs.daily_bytes,
        no_wait: true,
    };
    match compute.start(share) {
        Ok(()) => {}
        Err(MobileError::NotLinked | MobileError::AlreadyRunning | MobileError::BudgetSpent) => {
            return BackgroundOutcome::Skipped;
        }
        Err(MobileError::Failed { .. }) => return BackgroundOutcome::Retry,
    }
    // The timer stops the loop after `max_seconds`; a search in progress
    // may take a little longer to give up, so wait with a margin.
    let margin_ms = 30_000;
    if !compute.wait(max_seconds.saturating_mul(1000).saturating_add(margin_ms)) {
        compute.stop();
        compute.wait(margin_ms);
    }
    outcome_of(compute.status().ended)
}

fn outcome_of(ended: Option<Ended>) -> BackgroundOutcome {
    match ended {
        Some(Ended::Stopped | Ended::BudgetSpent | Ended::NoWork | Ended::ComputeOff) => {
            BackgroundOutcome::Done
        }
        Some(
            Ended::UpdateRequired { .. }
            | Ended::Disconnected
            | Ended::NotInTest
            | Ended::Blocked
            | Ended::TooManyDevices { .. },
        ) => BackgroundOutcome::NeedsVolunteer,
        Some(Ended::Busy) => BackgroundOutcome::Skipped,
        Some(Ended::Failed { .. }) | None => BackgroundOutcome::Retry,
    }
}

/// Asks a run of this process to stop (the system is taking the time
/// back). It keeps a half-searched star for the next run.
#[uniffi::export]
pub fn stop_background() {
    if let Some(compute) = lock(&crate::SHARED).as_ref() {
        compute.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefs_default_to_off_with_a_phone_sized_budget() {
        let dir = std::env::temp_dir().join(format!("naturae-bg-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let prefs = read_prefs(&dir);
        assert!(!prefs.enabled);
        assert_eq!(prefs.daily_bytes, Some(100_000_000));
        let on = BackgroundPrefs {
            enabled: true,
            jobs: 2,
            max_mbps: None,
            daily_bytes: None,
        };
        write_prefs(&dir, &on).unwrap();
        assert_eq!(read_prefs(&dir), on);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_job_that_is_switched_off_or_unlinked_is_skipped() {
        let dir = std::env::temp_dir().join(format!("naturae-bg-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let app_dir = dir.display().to_string();
        assert_eq!(
            run_in_background(app_dir.clone(), 5),
            BackgroundOutcome::Skipped
        );
        write_prefs(
            &dir,
            &BackgroundPrefs {
                enabled: true,
                ..BackgroundPrefs::default()
            },
        )
        .unwrap();
        // Switched on, but no token yet.
        assert_eq!(
            run_in_background(app_dir.clone(), 5),
            BackgroundOutcome::Skipped
        );
        stop_background();
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn ends_become_outcomes() {
        assert_eq!(outcome_of(Some(Ended::NoWork)), BackgroundOutcome::Done);
        assert_eq!(
            outcome_of(Some(Ended::BudgetSpent)),
            BackgroundOutcome::Done
        );
        assert_eq!(
            outcome_of(Some(Ended::Disconnected)),
            BackgroundOutcome::NeedsVolunteer
        );
        assert_eq!(
            outcome_of(Some(Ended::Failed {
                message: "x".into()
            })),
            BackgroundOutcome::Retry
        );
        assert_eq!(outcome_of(None), BackgroundOutcome::Retry);
    }
}

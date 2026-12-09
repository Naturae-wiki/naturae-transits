//! Shared data types.

use serde::{Deserialize, Serialize};

/// Raw rows of one sector for one star.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectorData {
    pub tic: u64,
    pub sector: u16,
    pub time: Vec<f64>,
    pub flux: Vec<f64>,
    pub flux_err: Vec<f64>,
    pub quality: Vec<i32>,
}

/// Prepared light curve: time in BTJD days, ascending; flux around 1.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LightCurve {
    pub time: Vec<f64>,
    pub flux: Vec<f64>,
    pub flux_err: Vec<f64>,
}

/// Tunable parameters of the search and the vetting checks. Read from JSON,
/// every field is required and unknown fields are refused.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Params {
    pub min_points: usize,
    pub detrend_window_days: f64,
    pub clip_sigma: f64,
    pub period_min_days: f64,
    pub bin_minutes: f64,
    pub duration_bins: Vec<u32>,
    pub max_duty_cycle: f64,
    pub periodic_snr_min: f64,
    pub single_durations_hours: Vec<f64>,
    pub single_snr_min: f64,
    pub max_single_dips: usize,
    pub gap_hours: f64,
    pub odd_even_sigma_max: f64,
    pub secondary_snr_max: f64,
    pub shape_ratio_max: f64,
    pub depth_max: f64,
    pub gap_fraction_max: f64,
    pub min_transits: u32,
    /// Two-event rule: an event counts when it holds at least this share of
    /// the cadences its box would hold without gaps.
    pub event_cover_min: f64,
    /// Two-event rule: the second strongest event must be at least this
    /// share of the depth of the strongest.
    pub event_depth_ratio_min: f64,
    /// Nominal cadence, for the expected point count of an event.
    pub cadence_minutes: f64,
    /// Fewest points a box centred on a point must hold to enter the
    /// single-box statistic (noise factor and dip search).
    pub noise_min_points: usize,
    /// A step between consecutive times of the cleaned curve longer than
    /// this ends a segment ([`crate::edges`]).
    pub segment_gap_days: f64,
    /// Events of the two-event rule and single-dip candidates centred
    /// closer than this to a segment end are not counted
    /// ([`crate::edges`]); not finite and positive disables the rule.
    pub edge_days: f64,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            min_points: 500,
            detrend_window_days: 1.0,
            clip_sigma: 5.0,
            period_min_days: 0.5,
            bin_minutes: 20.0,
            duration_bins: vec![3, 4, 6, 9, 12, 18],
            max_duty_cycle: 0.15,
            periodic_snr_min: 7.1,
            single_durations_hours: vec![1.0, 2.0, 3.0, 4.0, 6.0, 8.0],
            single_snr_min: 8.0,
            max_single_dips: 5,
            gap_hours: 0.5,
            odd_even_sigma_max: 3.0,
            secondary_snr_max: 5.0,
            shape_ratio_max: 1.3,
            depth_max: 0.05,
            gap_fraction_max: 0.5,
            min_transits: 2,
            event_cover_min: 0.5,
            event_depth_ratio_min: 0.5,
            cadence_minutes: 2.0,
            noise_min_points: 5,
            segment_gap_days: 0.5,
            edge_days: 0.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum SectorStatus {
    Analysed,
    InsufficientData,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SectorSummary {
    pub sector: u16,
    pub sha256: String,
    pub status: SectorStatus,
    pub n_points: usize,
    pub baseline_days: f64,
    /// Noise factor `F` of a 2-hour box on the cleaned curve
    /// ([`crate::noise`]); 1 when the sector has insufficient data.
    pub noise_factor: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Flag {
    OddEvenMismatch,
    SecondaryEclipse,
    VShaped,
    TooDeep,
    NearGaps,
    FewTransits,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeriodicSignal {
    pub sector: u16,
    pub period_days: f64,
    pub t0_btjd: f64,
    pub duration_days: f64,
    pub depth: f64,
    /// White error: from `flux_err` alone.
    pub depth_err: f64,
    /// `snr_white / noise_factor`; the threshold applies to this.
    pub snr: f64,
    /// `depth / depth_err`, as if the points were independent.
    pub snr_white: f64,
    /// Noise factor `F` of the box duration ([`crate::noise`]).
    pub noise_factor: f64,
    pub sde: f64,
    pub n_transits: u32,
    pub odd_depth: f64,
    pub even_depth: f64,
    /// Leave-one-event-out odd/even sigma divided by `noise_factor`.
    pub odd_even_sigma: f64,
    pub secondary_depth: f64,
    /// White snr of the box at half phase divided by `noise_factor`.
    pub secondary_snr: f64,
    pub shape_ratio: f64,
    pub gap_fraction: f64,
    /// Depth of the deepest event with `cover >= event_cover_min`
    /// ([`crate::events`]); 0 when there is no such event.
    pub max_event_depth: f64,
    pub flags: Vec<Flag>,
}

impl PeriodicSignal {
    /// True if any flag points to an eclipsing binary rather than a planet.
    pub fn likely_eclipsing_binary(&self) -> bool {
        self.flags.iter().any(|f| {
            matches!(
                f,
                Flag::OddEvenMismatch | Flag::SecondaryEclipse | Flag::VShaped | Flag::TooDeep
            )
        })
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SingleDip {
    pub sector: u16,
    pub t0_btjd: f64,
    pub duration_days: f64,
    pub depth: f64,
    /// White error: from `flux_err` alone.
    pub depth_err: f64,
    /// `snr_white / noise_factor`; the threshold applies to this.
    pub snr: f64,
    /// `depth / depth_err`, as if the points were independent.
    pub snr_white: f64,
    /// Noise factor `F` of the dip duration ([`crate::noise`]).
    pub noise_factor: f64,
    pub n_points: u32,
    pub shape_ratio: f64,
    pub near_gap: bool,
    pub matches_periodic: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub algorithm: String,
    pub params: Params,
    pub tic: u64,
    pub sectors: Vec<SectorSummary>,
    pub periodic: Vec<PeriodicSignal>,
    pub dips: Vec<SingleDip>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn signal(flags: Vec<Flag>) -> PeriodicSignal {
        PeriodicSignal {
            sector: 1,
            period_days: 3.0,
            t0_btjd: 1.0,
            duration_days: 0.1,
            depth: 0.01,
            depth_err: 0.001,
            snr: 10.0,
            snr_white: 12.0,
            noise_factor: 1.2,
            sde: 9.0,
            n_transits: 5,
            odd_depth: 0.01,
            even_depth: 0.01,
            odd_even_sigma: 0.5,
            secondary_depth: 0.0,
            secondary_snr: 0.0,
            shape_ratio: 1.0,
            gap_fraction: 0.1,
            max_event_depth: 0.011,
            flags,
        }
    }

    #[test]
    fn params_default_matches_table() {
        let p = Params::default();
        assert_eq!(p.min_points, 500);
        assert_eq!(p.detrend_window_days, 1.0);
        assert_eq!(p.clip_sigma, 5.0);
        assert_eq!(p.period_min_days, 0.5);
        assert_eq!(p.bin_minutes, 20.0);
        assert_eq!(p.duration_bins, vec![3, 4, 6, 9, 12, 18]);
        assert_eq!(p.max_duty_cycle, 0.15);
        assert_eq!(p.periodic_snr_min, 7.1);
        assert_eq!(p.single_durations_hours, vec![1.0, 2.0, 3.0, 4.0, 6.0, 8.0]);
        assert_eq!(p.single_snr_min, 8.0);
        assert_eq!(p.max_single_dips, 5);
        assert_eq!(p.gap_hours, 0.5);
        assert_eq!(p.odd_even_sigma_max, 3.0);
        assert_eq!(p.secondary_snr_max, 5.0);
        assert_eq!(p.shape_ratio_max, 1.3);
        assert_eq!(p.depth_max, 0.05);
        assert_eq!(p.gap_fraction_max, 0.5);
        assert_eq!(p.min_transits, 2);
        assert_eq!(p.event_cover_min, 0.5);
        assert_eq!(p.event_depth_ratio_min, 0.5);
        assert_eq!(p.cadence_minutes, 2.0);
        assert_eq!(p.noise_min_points, 5);
        assert_eq!(p.segment_gap_days, 0.5);
        assert_eq!(p.edge_days, 0.0);
    }

    #[test]
    fn params_json_is_complete_and_strict() {
        let p = Params::default();
        let json = serde_json::to_string(&p).unwrap();
        assert_eq!(serde_json::from_str::<Params>(&json).unwrap(), p);
        let mut v: serde_json::Value = serde_json::from_str(&json).unwrap();
        v["edge_days"] = serde_json::json!(0.25);
        let q: Params = serde_json::from_value(v.clone()).unwrap();
        assert_eq!(q.edge_days, 0.25);
        // Unknown and missing fields are refused.
        v["edge_day"] = serde_json::json!(0.1);
        assert!(serde_json::from_value::<Params>(v.clone()).is_err());
        let obj = v.as_object_mut().unwrap();
        obj.remove("edge_day");
        obj.remove("segment_gap_days");
        assert!(serde_json::from_value::<Params>(v).is_err());
    }

    #[test]
    fn report_round_trips_through_json() {
        let report = Report {
            algorithm: crate::ALGORITHM.to_string(),
            params: Params::default(),
            tic: 261136679,
            sectors: vec![SectorSummary {
                sector: 1,
                sha256: "ab".repeat(32),
                status: SectorStatus::Analysed,
                n_points: 17000,
                baseline_days: 26.5,
                noise_factor: 1.3,
            }],
            periodic: vec![signal(vec![Flag::VShaped, Flag::FewTransits])],
            dips: vec![SingleDip {
                sector: 1,
                t0_btjd: 1330.5,
                duration_days: 0.2,
                depth: 0.003,
                depth_err: 0.0004,
                snr: 8.5,
                snr_white: 8.5,
                noise_factor: 1.0,
                n_points: 140,
                shape_ratio: 1.1,
                near_gap: false,
                matches_periodic: true,
            }],
        };
        let json = serde_json::to_string(&report).unwrap();
        let back: Report = serde_json::from_str(&json).unwrap();
        assert_eq!(report, back);
    }

    #[test]
    fn eclipsing_binary_flags() {
        assert!(!signal(vec![Flag::NearGaps, Flag::FewTransits]).likely_eclipsing_binary());
        assert!(signal(vec![Flag::VShaped]).likely_eclipsing_binary());
    }
}

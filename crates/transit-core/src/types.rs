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
    /// A masked noise factor needs at least this many windows left after
    /// the mask; with fewer the unmasked factor is used ([`crate::noise`]).
    pub noise_min_windows: usize,
    /// Noise factor that divides the detection `snr` of each duration's
    /// best box ([`crate::bls::search_noise_aware`]).
    pub detection_noise: DetectionNoise,
    /// Noise factor that divides `odd_even_sigma` and `secondary_snr`
    /// ([`crate::vet`]).
    pub vetting_noise: VettingNoise,
    /// Periodic-variable label ([`crate::variable`]): least white `snr`;
    /// not finite and positive disables the label.
    pub variable_snr_min: f64,
    /// Periodic-variable label: fewest events with enough cover and away
    /// from the orbit edges.
    pub variable_min_events: usize,
    /// Secondary eclipse at any phase ([`crate::anywhere`]): on or off.
    pub secondary_anywhere: bool,
    /// Variation locked to the orbit ([`crate::phase_locked`]): on or off.
    pub phase_locked: bool,
    /// `PhaseLocked`: least correlation between the two parts' bin means.
    pub phase_locked_corr_min: f64,
    /// `PhaseLocked`: least amplitude, as a share of the box depth.
    pub phase_locked_amp_ratio_min: f64,
    /// `PhaseLocked`: least cycles per part (shorter part's span over the
    /// period) for the rule to be evaluated.
    pub phase_locked_min_cycles: f64,
    /// `PhaseLocked`: equal phase bins.
    pub phase_locked_bins: usize,
    /// `PhaseLocked`: fewest bins filled in both parts for the correlation.
    pub phase_locked_min_common_bins: usize,
    /// Engine 0.6: search each run of consecutive sectors as one curve
    /// ([`crate::joint`]). Off by default; when off it is absent from the
    /// JSON, so 0.5 parameters and reports are unchanged.
    #[serde(default, skip_serializing_if = "is_false")]
    pub joint_consecutive: bool,
}

fn is_false(b: &bool) -> bool {
    !*b
}

/// Which noise factor divides the detection `snr` ([`crate::noise`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DetectionNoise {
    /// Measured on the whole curve (engine 0.3).
    Whole,
    /// Measured without the windows centred near the box's transits.
    MaskedPrimary,
}

/// Which noise factor divides the binary checks ([`crate::noise`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum VettingNoise {
    /// Measured on the whole curve (engine 0.3).
    Whole,
    /// Measured without the windows centred near the box's transits.
    MaskedPrimary,
    /// Measured without the windows centred near the box's transits or
    /// near half phase.
    MaskedBoth,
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
            edge_days: 0.5,
            noise_min_windows: 100,
            detection_noise: DetectionNoise::Whole,
            vetting_noise: VettingNoise::MaskedBoth,
            variable_snr_min: 30.0,
            variable_min_events: 5,
            secondary_anywhere: true,
            phase_locked: true,
            phase_locked_corr_min: 0.8,
            phase_locked_amp_ratio_min: 0.5,
            phase_locked_min_cycles: 2.0,
            phase_locked_bins: 10,
            phase_locked_min_common_bins: 6,
            joint_consecutive: false,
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
    /// A variation of the pre-detrending curve locked to the orbit
    /// ([`crate::phase_locked`]).
    PhaseLocked,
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
    /// Noise factor `F` of the detection ([`crate::noise`],
    /// `detection_noise`).
    pub noise_factor: f64,
    /// Noise factor that divides `odd_even_sigma` and `secondary_snr`
    /// ([`crate::noise`], `vetting_noise`).
    pub vetting_noise_factor: f64,
    pub sde: f64,
    pub n_transits: u32,
    pub odd_depth: f64,
    pub even_depth: f64,
    /// Leave-one-event-out odd/even sigma divided by `vetting_noise_factor`.
    pub odd_even_sigma: f64,
    pub secondary_depth: f64,
    /// White snr of the box at half phase divided by `vetting_noise_factor`.
    pub secondary_snr: f64,
    pub shape_ratio: f64,
    pub gap_fraction: f64,
    /// Depth of the deepest event with `cover >= event_cover_min`
    /// ([`crate::events`]); 0 when there is no such event.
    pub max_event_depth: f64,
    /// Best leave-one-epoch-out box snr at any phase at least two durations
    /// from the primary, divided by `vetting_noise_factor`
    /// ([`crate::anywhere`]); `None` when the rule is off or no box could
    /// be evaluated.
    pub secondary_anywhere_snr: Option<f64>,
    /// Phase (in units of the period, from `t0`) of that box.
    pub secondary_anywhere_phase: Option<f64>,
    /// Correlation of the two parts' phase-bin means of the pre-detrending
    /// curve ([`crate::phase_locked`]); `None` when the rule is off or
    /// cannot be evaluated.
    pub phase_locked_corr: Option<f64>,
    /// Peak-to-peak of the pooled phase-bin means; `None` as above.
    pub phase_locked_amplitude: Option<f64>,
    pub flags: Vec<Flag>,
    /// The sectors searched together for this signal (engine 0.6 with
    /// `joint_consecutive`, [`crate::joint`]); empty, and absent from the
    /// JSON, for a signal of one sector.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub joint_sectors: Vec<u16>,
}

impl PeriodicSignal {
    /// True if any flag points to an eclipsing binary rather than a planet.
    pub fn likely_eclipsing_binary(&self) -> bool {
        self.flags.iter().any(|f| {
            matches!(
                f,
                Flag::OddEvenMismatch
                    | Flag::SecondaryEclipse
                    | Flag::VShaped
                    | Flag::TooDeep
                    | Flag::PhaseLocked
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

/// A sector with a strong periodic variation and no periodic transit
/// signal ([`crate::variable`]). Not a planet candidate: the star varies
/// and the transit search sees little there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PeriodicVariable {
    pub sector: u16,
    /// Period of the best white box ([`crate::bls::search`]).
    pub period_days: f64,
    /// White `snr` of that box.
    pub snr_white: f64,
    /// Depth of that box.
    pub amplitude: f64,
    /// Events of the box with enough cover and away from the orbit edges.
    pub n_events: u32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Report {
    pub algorithm: String,
    pub params: Params,
    pub tic: u64,
    pub sectors: Vec<SectorSummary>,
    pub periodic: Vec<PeriodicSignal>,
    pub dips: Vec<SingleDip>,
    /// Periodic-variable labels, by sector.
    pub variables: Vec<PeriodicVariable>,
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
            vetting_noise_factor: 1.1,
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
            secondary_anywhere_snr: Some(1.5),
            secondary_anywhere_phase: Some(0.27),
            phase_locked_corr: None,
            phase_locked_amplitude: None,
            flags,
            joint_sectors: Vec::new(),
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
        assert_eq!(p.edge_days, 0.5);
        assert_eq!(p.noise_min_windows, 100);
        assert_eq!(p.detection_noise, DetectionNoise::Whole);
        assert_eq!(p.vetting_noise, VettingNoise::MaskedBoth);
        assert_eq!(p.variable_snr_min, 30.0);
        assert_eq!(p.variable_min_events, 5);
        assert!(p.secondary_anywhere);
        assert!(p.phase_locked);
        assert_eq!(p.phase_locked_corr_min, 0.8);
        assert_eq!(p.phase_locked_amp_ratio_min, 0.5);
        assert_eq!(p.phase_locked_min_cycles, 2.0);
        assert_eq!(p.phase_locked_bins, 10);
        assert_eq!(p.phase_locked_min_common_bins, 6);
        assert!(!p.joint_consecutive);
        // Off, it is absent from the JSON: 0.5 parameter files and the
        // params of 0.5 reports and campaigns stay byte for byte the same,
        // and a 0.5 parameter file still reads.
        let json = serde_json::to_string(&p).unwrap();
        assert!(!json.contains("joint"));
        assert_eq!(serde_json::from_str::<Params>(&json).unwrap(), p);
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
    fn noise_choices_are_strings() {
        let p = Params {
            detection_noise: DetectionNoise::MaskedPrimary,
            vetting_noise: VettingNoise::MaskedBoth,
            ..Params::default()
        };
        let v = serde_json::to_value(&p).unwrap();
        assert_eq!(v["detection_noise"], "MaskedPrimary");
        assert_eq!(v["vetting_noise"], "MaskedBoth");
        assert_eq!(serde_json::to_value(VettingNoise::Whole).unwrap(), "Whole");
        assert_eq!(
            serde_json::to_value(VettingNoise::MaskedPrimary).unwrap(),
            "MaskedPrimary"
        );
        assert_eq!(serde_json::from_value::<Params>(v).unwrap(), p);
        let mut bad = serde_json::to_value(&p).unwrap();
        bad["vetting_noise"] = serde_json::json!("Masked");
        assert!(serde_json::from_value::<Params>(bad).is_err());
        let mut bad = serde_json::to_value(&p).unwrap();
        bad["detection_noise"] = serde_json::json!("MaskedBoth");
        assert!(serde_json::from_value::<Params>(bad).is_err());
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
            variables: vec![PeriodicVariable {
                sector: 2,
                period_days: 0.71,
                snr_white: 2223.0,
                amplitude: 0.05,
                n_events: 30,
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
        assert!(signal(vec![Flag::PhaseLocked]).likely_eclipsing_binary());
        assert!(signal(vec![Flag::NearGaps, Flag::PhaseLocked]).likely_eclipsing_binary());
    }
}

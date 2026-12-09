//! The protocol's digest of a result is the engine's digest of its report.

use transit_core::{Params, analyze::analyze};
use transit_protocol::{parse_envelope, sha256_hex};

#[test]
fn protocol_digest_matches_engine() {
    let file = std::fs::read(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../transit-core/tests/fixtures/pimen_s0001_lc.fits"
    ))
    .unwrap();
    let params = Params::default();
    let report = analyze(&[file.as_slice()], &params).unwrap();
    let json = report.canonical_json();

    assert_eq!(sha256_hex(json.as_bytes()), report.digest());

    let envelope = parse_envelope(&json).unwrap();
    assert_eq!(envelope.algorithm, report.algorithm);
    assert_eq!(
        envelope.params.get(),
        serde_json::to_string(&params).unwrap()
    );
    assert_eq!(envelope.tic, report.tic);
    let sectors: Vec<u16> = envelope.sectors.iter().map(|s| s.sector).collect();
    let expected: Vec<u16> = report.sectors.iter().map(|s| s.sector).collect();
    assert_eq!(sectors, expected);
    assert_eq!(envelope.tic, 261136679);
    assert_eq!(sectors, vec![1]);
    assert_eq!(
        envelope
            .sectors
            .iter()
            .map(|s| s.sha256.as_str())
            .collect::<Vec<_>>(),
        report
            .sectors
            .iter()
            .map(|s| s.sha256.as_str())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        envelope.signals(),
        report.periodic.len() + report.dips.len()
    );
}

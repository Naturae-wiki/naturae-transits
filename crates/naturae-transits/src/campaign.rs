//! The `campaign` commands: build a campaign file from a list of stars, and
//! send it (or change its state) with a verifier token.
//!
//! A campaign is experimental unless its maker says otherwise twice: `build`
//! writes `experimental: false` only with `--public`, and `upload` sends such
//! a file only with `--confirm-public` and only when its engine is this
//! program's own (`transit_core::ALGORITHM`). Whether that engine passed its
//! validation is not something this program can know: docs/validation.md says
//! it, and the site keeps the list of cleared engines. The site must enforce
//! its rule on what it receives; this program's checks only protect its own
//! users from a mistake.

use std::collections::HashMap;
use std::io::Write;
use std::path::Path;

use anyhow::{Context, Result, anyhow, bail};
use transit_core::{ALGORITHM, Params};
use transit_protocol::{CampaignFile, CampaignTask, MAX_CAMPAIGN_TASKS, MAX_SECTOR, MAX_TIC};

use crate::api::{Coordinator, user_error};
use crate::fetch::{Bucket, read_regular_file};

/// Largest target list or campaign file read (a campaign is at most 32 MiB
/// on the wire).
const MAX_FILE_BYTES: u64 = 32 << 20;

/// What `campaign build` is told besides the list.
pub struct BuildSpec {
    pub name: String,
    pub title: String,
    pub copies: u8,
    pub verify_permille: u16,
    pub deadline_hours: u16,
    pub priority: i32,
    /// Write a public campaign (`experimental: false`).
    pub public: bool,
}

/// Where a task's sectors come from.
pub enum Sectors<'a> {
    /// The sector of each line (several lines of one star make one task).
    AsListed,
    /// Every sector `1..=max_sector` the bucket has a light curve for.
    Probe { max_sector: u16, bucket: &'a Bucket },
}

/// The stars of a list, in first-seen order, with their sorted sectors.
/// `tic,sector,...`: the first two columns are used, any others ignored;
/// `#` comment lines and blank lines are skipped.
fn parse_list(text: &str) -> Result<Vec<(u64, Vec<u16>)>> {
    let mut lines = text
        .lines()
        .enumerate()
        .map(|(i, l)| (i + 1, l.trim()))
        .filter(|(_, l)| !l.is_empty() && !l.starts_with('#'));
    let Some((n, header)) = lines.next() else {
        bail!("no header line");
    };
    let columns: Vec<&str> = header.split(',').map(str::trim).collect();
    if columns.len() < 2 || columns[0] != "tic" || columns[1] != "sector" {
        bail!("line {n}: header is {header:?}, expected it to start with \"tic,sector\"");
    }
    let mut order: Vec<(u64, Vec<u16>)> = Vec::new();
    let mut index: HashMap<u64, usize> = HashMap::new();
    for (n, line) in lines {
        let fields: Vec<&str> = line.split(',').map(str::trim).collect();
        if fields.len() < columns.len() {
            bail!(
                "line {n}: {} fields, expected {}",
                fields.len(),
                columns.len()
            );
        }
        let tic: u64 = fields[0]
            .parse()
            .with_context(|| format!("line {n}: tic {:?}", fields[0]))?;
        let sector: u16 = fields[1]
            .parse()
            .with_context(|| format!("line {n}: sector {:?}", fields[1]))?;
        if !(1..=MAX_TIC).contains(&tic) {
            bail!("line {n}: tic {tic} is out of range (1 to {MAX_TIC})");
        }
        if !(1..=MAX_SECTOR).contains(&sector) {
            bail!("line {n}: sector {sector} is out of range (1 to {MAX_SECTOR})");
        }
        let at = *index.entry(tic).or_insert_with(|| {
            order.push((tic, Vec::new()));
            order.len() - 1
        });
        let sectors = &mut order[at].1;
        if let Err(place) = sectors.binary_search(&sector) {
            sectors.insert(place, sector);
        }
    }
    Ok(order)
}

/// Builds the campaign of the stars in `csv`. Returns it and the number of
/// stars left out because no sector had a light curve (only when probing).
/// The engine is this program's and the parameters are its defaults; the
/// campaign is experimental unless `spec.public`. A bucket error stops the
/// build: a star is never dropped because the network failed.
pub fn build(csv: &str, spec: &BuildSpec, sectors: Sectors<'_>) -> Result<(CampaignFile, usize)> {
    let stars = parse_list(csv)?;
    // Bounds first: probing is one bucket listing per star and sector.
    if let Sectors::Probe { max_sector, .. } = &sectors
        && !(1..=MAX_SECTOR).contains(max_sector)
    {
        bail!("--max-sector must be 1 to {MAX_SECTOR}, not {max_sector}");
    }
    if stars.len() > MAX_CAMPAIGN_TASKS {
        bail!(
            "{} stars: a campaign holds at most {MAX_CAMPAIGN_TASKS}",
            stars.len()
        );
    }
    let mut tasks = Vec::with_capacity(stars.len());
    let mut left_out = 0;
    for (tic, listed) in stars {
        let kept = match &sectors {
            Sectors::AsListed => listed,
            Sectors::Probe { max_sector, bucket } => {
                let mut kept = Vec::new();
                for sector in 1..=*max_sector {
                    crate::mast::check_task(tic, &[sector])?;
                    if bucket.find(tic, sector)?.is_some() {
                        kept.push(sector);
                    }
                }
                kept
            }
        };
        if kept.is_empty() {
            left_out += 1;
        } else {
            tasks.push(CampaignTask {
                tic,
                sectors: kept,
                priority: 0,
            });
        }
    }
    let campaign = CampaignFile {
        name: spec.name.clone(),
        title: spec.title.clone(),
        engine: ALGORITHM.to_string(),
        params: serde_json::to_string(&Params::default())?,
        copies: spec.copies,
        verify_permille: spec.verify_permille,
        deadline_hours: spec.deadline_hours,
        priority: spec.priority,
        experimental: !spec.public,
        tasks,
    };
    campaign
        .validate()
        .map_err(|e| anyhow!("the campaign is not valid: {e}"))?;
    Ok((campaign, left_out))
}

/// `campaign build`: reads the list, writes the campaign file, prints a
/// summary.
pub fn build_file(
    targets: &Path,
    out: &Path,
    spec: &BuildSpec,
    sectors: Sectors<'_>,
    stdout: &mut dyn Write,
) -> Result<()> {
    let bytes = read_regular_file(targets, MAX_FILE_BYTES)?;
    let text =
        String::from_utf8(bytes).map_err(|_| anyhow!("{} is not text", targets.display()))?;
    let (campaign, left_out) =
        build(&text, spec, sectors).with_context(|| format!("reading {}", targets.display()))?;
    let json = serde_json::to_string_pretty(&campaign)?;
    std::fs::write(out, json + "\n").with_context(|| format!("writing {}", out.display()))?;
    writeln!(
        stdout,
        "Campaign {}: {} tasks written to {} ({})",
        campaign.name,
        campaign.tasks.len(),
        out.display(),
        kind(&campaign)
    )?;
    if left_out > 0 {
        writeln!(
            stdout,
            "{left_out} stars left out: no light curve in any sector"
        )?;
    }
    for task in campaign.tasks.iter().take(3) {
        writeln!(stdout, "  TIC {} sectors {:?}", task.tic, task.sectors)?;
    }
    Ok(())
}

/// What a campaign is called in a summary.
fn kind(campaign: &CampaignFile) -> &'static str {
    if campaign.experimental {
        "experimental"
    } else {
        "public"
    }
}

/// `campaign upload`: validates the file, then sends it. A campaign that is
/// not experimental needs `confirm_public` and this program's own engine.
pub fn upload(
    api: &dyn Coordinator,
    file: &Path,
    confirm_public: bool,
    stdout: &mut dyn Write,
) -> Result<()> {
    let bytes = read_regular_file(file, MAX_FILE_BYTES)?;
    let campaign: CampaignFile =
        serde_json::from_slice(&bytes).with_context(|| format!("parsing {}", file.display()))?;
    campaign
        .validate()
        .map_err(|e| anyhow!("{} is not a valid campaign: {e}", file.display()))?;
    if !campaign.experimental {
        if campaign.engine != ALGORITHM {
            bail!(
                "{} is not marked experimental and is for engine {}; a public campaign is sent \
                 only for this program's own engine, {ALGORITHM}",
                file.display(),
                campaign.engine
            );
        }
        if !confirm_public {
            bail!(
                "{} is not marked experimental: its results would count in the site's public \
                 numbers. To send it as a public campaign, add --confirm-public",
                file.display()
            );
        }
    }
    api.upload_campaign(&campaign).map_err(user_error)?;
    writeln!(
        stdout,
        "Uploaded campaign {}: {} tasks ({})",
        campaign.name,
        campaign.tasks.len(),
        kind(&campaign)
    )?;
    Ok(())
}

/// `campaign pause|resume|close`: `state` is `paused`, `active` or `closed`.
pub fn set_state(
    api: &dyn Coordinator,
    name: &str,
    state: &str,
    stdout: &mut dyn Write,
) -> Result<()> {
    api.campaign_state(name, state).map_err(user_error)?;
    writeln!(stdout, "Campaign {name} is now {state}")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::collections::HashMap;

    use transit_protocol::{
        ClaimRequest, ClaimResponse, LinkGranted, LinkRequest, LinkStart, MeResponse,
        ReleaseReason, ResultReceipt, ResultSubmission, sector_prefix,
    };
    use uuid::Uuid;

    use super::*;
    use crate::api::ApiError;
    use crate::http_stub::{Reply, Stub};
    use crate::mast::query_escape;

    fn spec() -> BuildSpec {
        BuildSpec {
            name: "test-1".into(),
            title: "Test".into(),
            copies: 2,
            verify_permille: 100,
            deadline_hours: 48,
            priority: 0,
            public: false,
        }
    }

    const CSV: &str = "# comment\n\
        tic,sector,period_days\n\
        183985250,2,0.79\n\
        \n\
        184240683,2,1.62\n\
        # another\n\
        101000005,14,3.0\n";

    /// The campaign file kept in the repository is the one `campaign build`
    /// writes today from its list: an engine or parameter change that forgets
    /// to rebuild it fails here, not at the first claim (a client refuses a
    /// task whose engine or parameters are not its own).
    #[test]
    fn committed_campaign_is_this_engines() {
        let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../validation");
        let kept =
            std::fs::read_to_string(format!("{root}/campaigns/known-planets-test-1.json")).unwrap();
        let list = std::fs::read_to_string(format!("{root}/targets/planets-c.csv")).unwrap();
        let spec = BuildSpec {
            name: "known-planets-test-1".into(),
            title: "Test: known planets".into(),
            copies: 2,
            verify_permille: 100,
            deadline_hours: 48,
            priority: 0,
            public: false,
        };
        let (built, left_out) = build(&list, &spec, Sectors::AsListed).unwrap();
        assert_eq!(left_out, 0);
        assert_eq!(built.tasks.len(), 100);
        assert_eq!(built.engine, ALGORITHM);
        assert_eq!(
            kept,
            serde_json::to_string_pretty(&built).unwrap() + "\n",
            "rebuild validation/campaigns/known-planets-test-1.json with `campaign build`"
        );
    }

    #[test]
    fn build_from_csv_one_sector_each() {
        let (campaign, left_out) = build(CSV, &spec(), Sectors::AsListed).unwrap();
        assert_eq!(left_out, 0);
        let stars: Vec<(u64, Vec<u16>)> = campaign
            .tasks
            .iter()
            .map(|t| (t.tic, t.sectors.clone()))
            .collect();
        assert_eq!(
            stars,
            vec![
                (183985250, vec![2]),
                (184240683, vec![2]),
                (101000005, vec![14])
            ]
        );
        assert!(campaign.experimental);
        assert_eq!(campaign.engine, ALGORITHM);
        assert_eq!(
            campaign.params,
            serde_json::to_string(&Params::default()).unwrap()
        );
        assert_eq!(
            (
                campaign.copies,
                campaign.verify_permille,
                campaign.deadline_hours
            ),
            (2, 100, 48)
        );
        campaign.validate().unwrap();
    }

    #[test]
    fn build_merges_lines_of_one_star() {
        let csv = "tic,sector\n5,14\n7,1\n5,2\n5,14\n";
        let (campaign, _) = build(csv, &spec(), Sectors::AsListed).unwrap();
        assert_eq!(campaign.tasks.len(), 2);
        assert_eq!(campaign.tasks[0].tic, 5);
        assert_eq!(campaign.tasks[0].sectors, vec![2, 14]);
        assert_eq!(campaign.tasks[1].sectors, vec![1]);
    }

    #[test]
    fn build_rejects_bad_tic() {
        let err = build("tic,sector\n5,1\n0,1\n", &spec(), Sectors::AsListed).unwrap_err();
        assert!(err.to_string().contains("line 3"), "{err}");
        for bad in [
            "tic,sector\nabc,1\n",
            "tic,sector\n5,0\n",
            "tic,sector\n5,1000\n",
            "tic,sector\n10000000000,1\n",
            "tic,sector\n5\n",
            "sector,tic\n1,5\n",
            "",
            "tic,sector\n",
        ] {
            assert!(build(bad, &spec(), Sectors::AsListed).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn build_rejects_values_the_protocol_refuses() {
        let mut bad = spec();
        bad.copies = 4;
        assert!(build(CSV, &bad, Sectors::AsListed).is_err());
        let mut bad = spec();
        bad.name = "Not A Name".into();
        assert!(build(CSV, &bad, Sectors::AsListed).is_err());
    }

    fn bucket_listing(tic: u64, sector: u16, key: Option<&str>) -> (String, Reply) {
        let contents = key
            .map(|k| format!("<Contents><Key>{k}</Key><Size>1</Size></Contents>"))
            .unwrap_or_default();
        (
            format!(
                "/?list-type=2&prefix={}",
                query_escape(&sector_prefix(tic, sector).unwrap())
            ),
            Reply::ok(format!(
                "<?xml version=\"1.0\"?><ListBucketResult><Name>b</Name>\
                 <IsTruncated>false</IsTruncated>{contents}</ListBucketResult>"
            )),
        )
    }

    #[test]
    fn build_all_sectors_probes_bucket() {
        let tic = 261136679u64;
        let name = |s: u16, stamp: &str| {
            format!(
                "{}tess{stamp}-s{s:04}-{tic:016}-0120-s_lc.fits",
                sector_prefix(tic, s).unwrap()
            )
        };
        let mut routes = HashMap::new();
        for sector in 1..=14u16 {
            let key = match sector {
                1 => Some(name(1, "2018206045859")),
                13 => Some(name(13, "2019198215352")),
                _ => None,
            };
            let (path, reply) = bucket_listing(tic, sector, key.as_deref());
            routes.insert(path, reply);
        }
        // A star with nothing anywhere is left out and counted.
        for sector in 1..=14u16 {
            let (path, reply) = bucket_listing(42, sector, None);
            routes.insert(path, reply);
        }
        let stub = Stub::start(routes);
        let bucket = Bucket::local(&stub.base());
        let (campaign, left_out) = build(
            "tic,sector\n261136679,1\n42,1\n",
            &spec(),
            Sectors::Probe {
                max_sector: 14,
                bucket: &bucket,
            },
        )
        .unwrap();
        assert_eq!(left_out, 1);
        assert_eq!(campaign.tasks.len(), 1);
        assert_eq!(campaign.tasks[0].tic, tic);
        assert_eq!(campaign.tasks[0].sectors, vec![1, 13]);
        // One listing per star-sector.
        assert_eq!(stub.seen().len(), 28);
    }

    #[test]
    fn build_all_sectors_stops_on_a_bucket_error() {
        // Every listing answers 404: the star is not "left out", the build fails.
        let stub = Stub::start(HashMap::new());
        let bucket = Bucket::local(&stub.base());
        let err = build(
            "tic,sector\n5,1\n",
            &spec(),
            Sectors::Probe {
                max_sector: 3,
                bucket: &bucket,
            },
        );
        assert!(err.is_err());
    }

    #[test]
    fn build_checks_its_bounds_before_probing_the_bucket() {
        let stub = Stub::start(HashMap::new());
        let bucket = Bucket::local(&stub.base());
        let probe = |max_sector| Sectors::Probe {
            max_sector,
            bucket: &bucket,
        };
        for max_sector in [0, MAX_SECTOR + 1, u16::MAX] {
            let err = build("tic,sector\n5,1\n", &spec(), probe(max_sector)).unwrap_err();
            assert!(err.to_string().contains("max-sector"), "{err}");
        }
        let many: String = std::iter::once("tic,sector".to_string())
            .chain((1..=MAX_CAMPAIGN_TASKS as u64 + 1).map(|tic| format!("{tic},1")))
            .collect::<Vec<_>>()
            .join("\n");
        let err = build(&many, &spec(), probe(3)).unwrap_err();
        assert!(err.to_string().contains("100000"), "{err}");
        assert!(stub.seen().is_empty(), "{:?}", stub.seen());
    }

    #[test]
    fn build_writes_a_public_campaign_only_when_asked() {
        let mut public = spec();
        public.public = true;
        let dir = temp_dir();
        let list = dir.join("list.csv");
        let file = dir.join("campaign.json");
        std::fs::write(&list, CSV).unwrap();
        let mut summaries = Vec::new();
        let mut written = Vec::new();
        for spec in [&spec(), &public] {
            let mut out = Vec::new();
            build_file(&list, &file, spec, Sectors::AsListed, &mut out).unwrap();
            summaries.push(String::from_utf8(out).unwrap());
            let campaign: CampaignFile =
                serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
            written.push(campaign);
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(written[0].experimental);
        assert!(!written[1].experimental);
        assert_eq!(written[1].engine, ALGORITHM);
        assert!(summaries[0].contains("(experimental)"), "{}", summaries[0]);
        assert!(summaries[1].contains("(public)"), "{}", summaries[1]);
    }

    /// Uploads a public campaign for `engine`; returns what `upload` said and
    /// the campaigns that reached the coordinator.
    fn upload_public(engine: &str, confirm: bool) -> (Result<String>, Vec<CampaignFile>) {
        let dir = temp_dir();
        let file = dir.join("campaign.json");
        let mut public = spec();
        public.public = true;
        let (mut campaign, _) = build(CSV, &public, Sectors::AsListed).unwrap();
        campaign.engine = engine.into();
        std::fs::write(&file, serde_json::to_string(&campaign).unwrap()).unwrap();
        let api = Recording::default();
        let mut out = Vec::new();
        let said = upload(&api, &file, confirm, &mut out).map(|()| String::from_utf8(out).unwrap());
        std::fs::remove_dir_all(&dir).unwrap();
        (said, api.uploaded.into_inner())
    }

    #[test]
    fn upload_refuses_a_public_campaign_that_is_not_confirmed() {
        let (said, sent) = upload_public(ALGORITHM, false);
        let err = said.unwrap_err().to_string();
        assert!(
            err.contains("not marked experimental") && err.contains("--confirm-public"),
            "{err}"
        );
        assert!(sent.is_empty());
    }

    #[test]
    fn upload_refuses_a_public_campaign_of_another_engine_even_confirmed() {
        for confirm in [false, true] {
            let (said, sent) = upload_public("transit-core 9.9.9", confirm);
            let err = said.unwrap_err().to_string();
            assert!(
                err.contains("not marked experimental")
                    && err.contains("transit-core 9.9.9")
                    && err.contains(ALGORITHM),
                "{err}"
            );
            assert!(sent.is_empty());
        }
    }

    #[test]
    fn upload_sends_a_confirmed_public_campaign_of_this_engine() {
        let (said, sent) = upload_public(ALGORITHM, true);
        let said = said.unwrap();
        assert!(said.contains("(public)"), "{said}");
        assert_eq!(sent.len(), 1);
        assert!(!sent[0].experimental);
    }

    #[test]
    fn confirm_public_does_not_make_an_experimental_campaign_public() {
        let dir = temp_dir();
        let file = dir.join("campaign.json");
        let (campaign, _) = build(CSV, &spec(), Sectors::AsListed).unwrap();
        std::fs::write(&file, serde_json::to_string(&campaign).unwrap()).unwrap();
        let api = Recording::default();
        upload(&api, &file, true, &mut Vec::new()).unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(api.uploaded.borrow()[0].experimental);
    }

    #[derive(Default)]
    struct Recording {
        uploaded: RefCell<Vec<CampaignFile>>,
        states: RefCell<Vec<(String, String)>>,
    }

    impl Coordinator for Recording {
        fn link_start(&self, _: &LinkRequest) -> Result<LinkStart, ApiError> {
            unreachable!()
        }
        fn link_poll(&self, _: &str) -> Result<LinkGranted, ApiError> {
            unreachable!()
        }
        fn claim(&self, _: &ClaimRequest) -> Result<ClaimResponse, ApiError> {
            unreachable!()
        }
        fn submit(&self, _: Uuid, _: &ResultSubmission) -> Result<ResultReceipt, ApiError> {
            unreachable!()
        }
        fn release(&self, _: Uuid, _: ReleaseReason) -> Result<(), ApiError> {
            unreachable!()
        }
        fn me(&self) -> Result<MeResponse, ApiError> {
            unreachable!()
        }
        fn unlink(&self) -> Result<(), ApiError> {
            unreachable!()
        }
        fn upload_campaign(&self, c: &CampaignFile) -> Result<(), ApiError> {
            self.uploaded.borrow_mut().push(c.clone());
            Ok(())
        }
        fn campaign_state(&self, name: &str, state: &str) -> Result<(), ApiError> {
            self.states
                .borrow_mut()
                .push((name.to_string(), state.to_string()));
            Ok(())
        }
    }

    fn temp_dir() -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "naturae-transits-campaign-{}-{}",
            std::process::id(),
            crate::fetch::part_token()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn upload_sends_campaign() {
        let dir = temp_dir();
        let list = dir.join("list.csv");
        let file = dir.join("campaign.json");
        std::fs::write(&list, CSV).unwrap();
        let mut out = Vec::new();
        build_file(&list, &file, &spec(), Sectors::AsListed, &mut out).unwrap();
        let summary = String::from_utf8(out).unwrap();
        assert!(
            summary.contains("3 tasks") && summary.contains("TIC 183985250"),
            "{summary}"
        );
        let api = Recording::default();
        upload(&api, &file, false, &mut Vec::new()).unwrap();
        let sent = api.uploaded.borrow();
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0].name, "test-1");
        assert_eq!(sent[0].tasks.len(), 3);
        assert!(sent[0].experimental);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn upload_refuses_an_invalid_file_before_sending() {
        let dir = temp_dir();
        let file = dir.join("campaign.json");
        let (mut campaign, _) = build(CSV, &spec(), Sectors::AsListed).unwrap();
        campaign.tasks[0].tic = 0;
        std::fs::write(&file, serde_json::to_string(&campaign).unwrap()).unwrap();
        let api = Recording::default();
        assert!(upload(&api, &file, false, &mut Vec::new()).is_err());
        assert!(api.uploaded.borrow().is_empty());
        std::fs::write(&file, "{not json").unwrap();
        assert!(upload(&api, &file, false, &mut Vec::new()).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn state_commands_reach_the_coordinator() {
        let api = Recording::default();
        set_state(&api, "test-1", "paused", &mut Vec::new()).unwrap();
        assert_eq!(
            *api.states.borrow(),
            vec![("test-1".to_string(), "paused".to_string())]
        );
    }
}

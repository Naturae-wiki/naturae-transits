//! Minimal FITS binary-table reader.

use std::collections::BTreeMap;

use crate::types::SectorData;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum FitsError {
    #[error("file is truncated")]
    Truncated,
    #[error("not a FITS file")]
    NotFits,
    #[error("missing header key {0}")]
    MissingKey(&'static str),
    #[error("missing column {0}")]
    MissingColumn(&'static str),
    /// The format as found in the file, reduced to printable ASCII (see
    /// [`printable`]) so it can be shown on a terminal.
    #[error("unsupported column format {0}")]
    UnsupportedColumn(String),
    #[error("a header has more than {0} cards")]
    HeaderTooLarge(usize),
    #[error("header value {0} is out of range")]
    OutOfRange(&'static str),
}

const BLOCK: usize = 2880;
const CARD: usize = 80;

/// Most cards (END excluded) accepted in one header. SPOC light-curve
/// headers hold a few hundred cards per HDU; 10,000 cards is 278 blocks
/// (800 KB) of header, far above any real file, and bounds the work a
/// hostile file can ask for.
const MAX_HEADER_CARDS: usize = 10_000;

/// Most axes (NAXIS) and table fields (TFIELDS): the limits of the FITS
/// standard, whose indexed keywords have at most three digits.
const MAX_NAXIS: usize = 999;
const MAX_TFIELDS: usize = 999;

/// Most characters of file text shown in an error.
const MAX_SHOWN: usize = 40;

/// Parsed header: the value field of each keyword (its first card with a
/// `= ` value indicator, as a linear scan would find it) and the offset of
/// the first byte after the header.
struct Header<'a> {
    values: BTreeMap<&'a [u8], &'a [u8]>,
    end: usize,
}

impl Header<'_> {
    /// Raw value field of a keyword card, comment removed, trimmed.
    fn raw(&self, key: &str) -> Option<String> {
        self.values
            .get(key.as_bytes())
            .map(|field| parse_value(field))
    }

    fn int(&self, key: &'static str) -> Result<i64, FitsError> {
        self.raw(key)
            .ok_or(FitsError::MissingKey(key))?
            .parse()
            .map_err(|_| FitsError::NotFits)
    }

    fn size(&self, key: &'static str) -> Result<usize, FitsError> {
        usize::try_from(self.int(key)?).map_err(|_| FitsError::NotFits)
    }
}

/// File text made safe to show: printable ASCII only (anything else becomes
/// `?`), at most [`MAX_SHOWN`] characters, then `...` if cut.
fn printable(s: &str) -> String {
    let mut out: String = s
        .chars()
        .take(MAX_SHOWN)
        .map(|c| {
            if c == ' ' || c.is_ascii_graphic() {
                c
            } else {
                '?'
            }
        })
        .collect();
    if s.chars().nth(MAX_SHOWN).is_some() {
        out.push_str("...");
    }
    out
}

/// Extracts a value from a card field: unquotes strings, drops comments.
fn parse_value(field: &[u8]) -> String {
    let field = field.trim_ascii_start();
    let mut out = Vec::new();
    if let Some(quoted) = field.strip_prefix(b"'") {
        let mut it = quoted.iter().peekable();
        while let Some(&c) = it.next() {
            if c == b'\'' {
                if it.peek() == Some(&&b'\'') {
                    it.next();
                } else {
                    break;
                }
            }
            out.push(c);
        }
    } else {
        out.extend(field.iter().take_while(|&&c| c != b'/'));
    }
    String::from_utf8_lossy(&out).trim().to_string()
}

/// Reads the header starting at `start`, which must be block aligned.
/// Refuses headers of more than [`MAX_HEADER_CARDS`] cards.
fn read_header(bytes: &[u8], start: usize) -> Result<Header<'_>, FitsError> {
    let mut values = BTreeMap::new();
    let mut n_cards = 0usize;
    let mut pos = start;
    loop {
        let block_end = pos.checked_add(BLOCK).ok_or(FitsError::Truncated)?;
        let block = bytes.get(pos..block_end).ok_or(FitsError::Truncated)?;
        for card in block.as_chunks::<CARD>().0 {
            if card.starts_with(b"END     ") {
                return Ok(Header {
                    values,
                    end: block_end,
                });
            }
            if n_cards == MAX_HEADER_CARDS {
                return Err(FitsError::HeaderTooLarge(MAX_HEADER_CARDS));
            }
            n_cards += 1;
            if let Some((key, rest)) = card.split_first_chunk::<8>()
                && let Some(field) = rest.strip_prefix(b"= ")
            {
                values.entry(key.trim_ascii()).or_insert(field);
            }
        }
        pos = block_end;
    }
}

fn padded(len: usize) -> Result<usize, FitsError> {
    len.div_ceil(BLOCK)
        .checked_mul(BLOCK)
        .ok_or(FitsError::NotFits)
}

/// Size in bytes of the data unit that follows a header (without padding).
fn data_len(h: &Header) -> Result<usize, FitsError> {
    let naxis = h.size("NAXIS")?;
    if naxis > MAX_NAXIS {
        return Err(FitsError::OutOfRange("NAXIS"));
    }
    let mut cells: usize = if naxis == 0 { 0 } else { 1 };
    for n in 1..=naxis {
        let dim = h
            .raw(&format!("NAXIS{n}"))
            .and_then(|v| v.parse::<usize>().ok())
            .ok_or(FitsError::MissingKey("NAXISn"))?;
        cells = cells.checked_mul(dim).ok_or(FitsError::NotFits)?;
    }
    let pcount = h.raw("PCOUNT").and_then(|v| v.parse::<usize>().ok());
    let gcount = h.raw("GCOUNT").and_then(|v| v.parse::<usize>().ok());
    let bytes_per =
        usize::try_from(h.int("BITPIX")?.unsigned_abs() / 8).map_err(|_| FitsError::NotFits)?;
    cells
        .checked_add(pcount.unwrap_or(0))
        .and_then(|c| c.checked_mul(gcount.unwrap_or(1)))
        .and_then(|c| c.checked_mul(bytes_per))
        .ok_or(FitsError::NotFits)
}

/// Walks the HDUs after the table so a cut-off file is reported as such.
fn check_remaining_hdus(bytes: &[u8], mut pos: usize) -> Result<(), FitsError> {
    while pos < bytes.len() {
        let h = read_header(bytes, pos)?;
        let end = h
            .end
            .checked_add(padded(data_len(&h)?)?)
            .ok_or(FitsError::Truncated)?;
        if end > bytes.len() {
            return Err(FitsError::Truncated);
        }
        pos = end;
    }
    Ok(())
}

struct Column {
    offset: usize,
    form: String,
}

/// Width in bytes of a binary-table format such as `1D` or `20A`.
fn form_width(form: &str) -> Result<usize, FitsError> {
    let unsupported = || FitsError::UnsupportedColumn(printable(form));
    let digits = form.bytes().take_while(u8::is_ascii_digit).count();
    let repeat: usize = if digits == 0 {
        1
    } else {
        form.get(..digits)
            .unwrap_or_default()
            .parse()
            .map_err(|_| unsupported())?
    };
    let unit = match form.as_bytes().get(digits..).unwrap_or_default() {
        [b'D' | b'K'] => 8,
        [b'E' | b'J'] => 4,
        [b'I'] => 2,
        [b'B' | b'L' | b'A'] => 1,
        _ => return Err(unsupported()),
    };
    repeat.checked_mul(unit).ok_or_else(unsupported)
}

/// Finds a required column and checks that it is a single value of `form`.
fn find_column<'a>(
    columns: &'a [(String, Column)],
    name: &'static str,
    form: &str,
) -> Result<&'a Column, FitsError> {
    let (_, col) = columns
        .iter()
        .find(|(n, _)| n == name)
        .ok_or(FitsError::MissingColumn(name))?;
    if col.form != form && col.form != format!("1{form}") {
        return Err(FitsError::UnsupportedColumn(printable(&col.form)));
    }
    Ok(col)
}

fn field<const N: usize>(row: &[u8], offset: usize) -> Result<[u8; N], FitsError> {
    let end = offset.checked_add(N).ok_or(FitsError::NotFits)?;
    row.get(offset..end)
        .and_then(|s| s.try_into().ok())
        .ok_or(FitsError::NotFits)
}

/// Reads the raw rows of a SPOC light-curve file held in memory.
pub fn read_sector(bytes: &[u8]) -> Result<SectorData, FitsError> {
    if !bytes.starts_with(b"SIMPLE  =") {
        return Err(FitsError::NotFits);
    }
    let primary = read_header(bytes, 0)?;
    let tic = u64::try_from(primary.int("TICID")?).map_err(|_| FitsError::NotFits)?;
    let sector = u16::try_from(primary.int("SECTOR")?).map_err(|_| FitsError::NotFits)?;

    let ext_start = primary
        .end
        .checked_add(padded(data_len(&primary)?)?)
        .ok_or(FitsError::Truncated)?;

    let ext = read_header(bytes, ext_start)?;
    if ext.raw("XTENSION").as_deref() != Some("BINTABLE") {
        return Err(FitsError::NotFits);
    }
    let row_bytes = ext.size("NAXIS1")?;
    // Zero-width rows would let any NAXIS2 fit in no bytes (and make
    // chunks_exact panic).
    if row_bytes == 0 {
        return Err(FitsError::NotFits);
    }
    let n_rows = ext.size("NAXIS2")?;
    let n_fields = ext.size("TFIELDS")?;
    if n_fields > MAX_TFIELDS {
        return Err(FitsError::OutOfRange("TFIELDS"));
    }
    let table_len = row_bytes.checked_mul(n_rows).ok_or(FitsError::NotFits)?;
    let data_end = ext
        .end
        .checked_add(padded(data_len(&ext)?)?)
        .ok_or(FitsError::Truncated)?;
    let data = bytes.get(ext.end..data_end).ok_or(FitsError::Truncated)?;
    // From here n_rows * row_bytes bytes are present, so the allocations
    // below are bounded by the file size.
    let data = data.get(..table_len).ok_or(FitsError::Truncated)?;
    check_remaining_hdus(bytes, data_end)?;

    let mut columns: Vec<(String, Column)> = Vec::new();
    let mut offset = 0usize;
    for i in 1..=n_fields {
        let name = ext.raw(&format!("TTYPE{i}")).unwrap_or_default();
        let form = ext
            .raw(&format!("TFORM{i}"))
            .ok_or(FitsError::MissingKey("TFORMn"))?;
        let width = form_width(&form)?;
        columns.push((name, Column { offset, form }));
        offset = offset.checked_add(width).ok_or(FitsError::NotFits)?;
    }
    if offset > row_bytes {
        return Err(FitsError::NotFits);
    }

    let time = find_column(&columns, "TIME", "D")?.offset;
    let flux = find_column(&columns, "PDCSAP_FLUX", "E")?.offset;
    let flux_err = find_column(&columns, "PDCSAP_FLUX_ERR", "E")?.offset;
    let quality = find_column(&columns, "QUALITY", "J")?.offset;

    let mut out = SectorData {
        tic,
        sector,
        time: Vec::with_capacity(n_rows),
        flux: Vec::with_capacity(n_rows),
        flux_err: Vec::with_capacity(n_rows),
        quality: Vec::with_capacity(n_rows),
    };
    for row in data.chunks_exact(row_bytes).take(n_rows) {
        out.time.push(f64::from_be_bytes(field(row, time)?));
        out.flux
            .push(f64::from(f32::from_be_bytes(field(row, flux)?)));
        out.flux_err
            .push(f64::from(f32::from_be_bytes(field(row, flux_err)?)));
        out.quality.push(i32::from_be_bytes(field(row, quality)?));
    }
    Ok(out)
}

/// Test-only FITS writer shared by the tests of several modules.
#[cfg(test)]
pub(crate) mod testutil {
    use crate::types::SectorData;

    fn card(text: &str) -> Vec<u8> {
        let mut c = text.as_bytes().to_vec();
        assert!(c.len() <= 80);
        c.resize(80, b' ');
        c
    }

    fn pad(mut v: Vec<u8>, fill: u8) -> Vec<u8> {
        while !v.len().is_multiple_of(2880) {
            v.push(fill);
        }
        v
    }

    fn header(cards: &[String]) -> Vec<u8> {
        let mut v = Vec::new();
        for c in cards {
            v.extend(card(c));
        }
        v.extend(card("END"));
        pad(v, b' ')
    }

    /// Builds a FITS file with a bintable of the given columns (name, form
    /// letter) and already-encoded row data.
    pub(crate) fn file(
        tic: u64,
        sector: u16,
        columns: &[(&str, &str)],
        rows: usize,
        data: Vec<u8>,
    ) -> Vec<u8> {
        file_with_cards(tic, sector, columns, rows, data, &[], &[])
    }

    /// Number of cards (END excluded) that [`file_with_cards`] writes before
    /// the extra cards: in the primary header, and in the table header for
    /// `n_columns` columns.
    pub(crate) const PRIMARY_CARDS: usize = 6;
    pub(crate) fn table_cards(n_columns: usize) -> usize {
        8 + 2 * n_columns
    }

    /// [`file`] with extra cards appended to the primary and table headers.
    pub(crate) fn file_with_cards(
        tic: u64,
        sector: u16,
        columns: &[(&str, &str)],
        rows: usize,
        data: Vec<u8>,
        extra_primary: &[String],
        extra_table: &[String],
    ) -> Vec<u8> {
        let mut primary = vec![
            "SIMPLE  =                    T".into(),
            "BITPIX  =                    8".into(),
            "NAXIS   =                    0".into(),
            "EXTEND  =                    T".into(),
            format!("TICID   = {tic:>20}"),
            format!("SECTOR  = {sector:>20}"),
        ];
        primary.extend_from_slice(extra_primary);
        let mut out = header(&primary);
        let width = |f: &str| match f {
            "D" => 8,
            "E" | "J" => 4,
            _ => unreachable!(),
        };
        let naxis1: usize = columns.iter().map(|c| width(c.1)).sum();
        let mut cards = vec![
            "XTENSION= 'BINTABLE'".to_string(),
            "BITPIX  =                    8".into(),
            "NAXIS   =                    2".into(),
            format!("NAXIS1  = {naxis1:>20}"),
            format!("NAXIS2  = {rows:>20}"),
            "PCOUNT  =                    0".into(),
            "GCOUNT  =                    1".into(),
            format!("TFIELDS = {:>20}", columns.len()),
        ];
        for (i, (name, form)) in columns.iter().enumerate() {
            cards.push(format!("{:<8}= '{}'", format!("TTYPE{}", i + 1), name));
            cards.push(format!("{:<8}= '1{}'", format!("TFORM{}", i + 1), form));
        }
        cards.extend_from_slice(extra_table);
        out.extend(header(&cards));
        out.extend(pad(data, 0));
        out
    }

    /// Writes a sector back to FITS bytes (flux is stored as f32, like SPOC).
    pub(crate) fn write_sector(d: &SectorData) -> Vec<u8> {
        let columns = [
            ("TIME", "D"),
            ("PDCSAP_FLUX", "E"),
            ("PDCSAP_FLUX_ERR", "E"),
            ("QUALITY", "J"),
        ];
        let mut data = Vec::new();
        for i in 0..d.time.len() {
            data.extend(d.time[i].to_be_bytes());
            data.extend((d.flux[i] as f32).to_be_bytes());
            data.extend((d.flux_err[i] as f32).to_be_bytes());
            data.extend(d.quality[i].to_be_bytes());
        }
        file(d.tic, d.sector, &columns, d.time.len(), data)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURE: &[u8] = include_bytes!("../tests/fixtures/pimen_s0001_lc.fits");
    const GOLDEN: &str = include_str!("../tests/golden/pimen_s0001.json");

    /// Parses a Python `float.hex()` string (or "nan") into an f64.
    fn parse_hex(s: &str) -> f64 {
        if s == "nan" {
            return f64::NAN;
        }
        let (neg, s) = match s.strip_prefix('-') {
            Some(r) => (true, r),
            None => (false, s),
        };
        let s = s.strip_prefix("0x").unwrap();
        let (mant, exp) = s.split_once('p').unwrap();
        let exp: i32 = exp.parse().unwrap();
        let (int, frac) = mant.split_once('.').unwrap();
        let mut value = u64::from_str_radix(int, 16).unwrap() as f64;
        let mut scale = 1.0 / 16.0;
        for c in frac.chars() {
            value += c.to_digit(16).unwrap() as f64 * scale;
            scale /= 16.0;
        }
        // Power of two by repeated exact multiplication.
        let mut p = 1.0f64;
        for _ in 0..exp.unsigned_abs() {
            p *= 2.0;
        }
        let v = if exp < 0 { value / p } else { value * p };
        if neg { -v } else { v }
    }

    fn same(a: f64, b: f64) -> bool {
        (a.is_nan() && b.is_nan()) || a.to_bits() == b.to_bits()
    }

    #[test]
    fn hex_helper_works() {
        assert_eq!(parse_hex("0x1.8000000000000p+1"), 3.0);
        assert_eq!(parse_hex("-0x1.0000000000000p-1"), -0.5);
        assert_eq!(parse_hex("0x0.0p+0"), 0.0);
    }

    #[test]
    fn fixture_matches_golden() {
        let g: serde_json::Value = serde_json::from_str(GOLDEN).unwrap();
        let d = read_sector(FIXTURE).unwrap();
        assert_eq!(d.tic, 261136679);
        assert_eq!(d.sector, 1);
        assert_eq!(d.tic, g["tic"].as_u64().unwrap());
        assert_eq!(d.sector as u64, g["sector"].as_u64().unwrap());
        let n = g["n_rows"].as_u64().unwrap() as usize;
        assert_eq!(d.time.len(), n);
        assert_eq!(d.flux.len(), n);
        assert_eq!(d.flux_err.len(), n);
        assert_eq!(d.quality.len(), n);
        let zeros = d.quality.iter().filter(|&&q| q == 0).count();
        assert_eq!(zeros as u64, g["n_quality_zero"].as_u64().unwrap());
        let rows = g["rows"].as_object().unwrap();
        assert_eq!(rows.len(), 3);
        for (idx, row) in rows {
            let i: usize = idx.parse().unwrap();
            let h = |k: &str| parse_hex(row[k].as_str().unwrap());
            assert!(same(d.time[i], h("time")), "time[{i}]");
            assert!(same(d.flux[i], h("pdcsap_flux")), "flux[{i}]");
            assert!(same(d.flux_err[i], h("pdcsap_flux_err")), "flux_err[{i}]");
            assert_eq!(d.quality[i] as f64, h("quality"), "quality[{i}]");
        }
    }

    /// Builds a FITS file with a bintable of the named D/E/E/J columns.
    fn build(columns: &[(&str, &str)], rows: usize) -> Vec<u8> {
        let mut data = Vec::new();
        for r in 0..rows {
            for (_, form) in columns {
                match *form {
                    "D" => data.extend((1000.0 + r as f64).to_be_bytes()),
                    "E" => data.extend((2.0f32 * (r as f32 + 1.0)).to_be_bytes()),
                    _ => data.extend((r as i32 * 4).to_be_bytes()),
                }
            }
        }
        testutil::file(261136679, 1, columns, rows, data)
    }

    const FULL: [(&str, &str); 4] = [
        ("TIME", "D"),
        ("PDCSAP_FLUX", "E"),
        ("PDCSAP_FLUX_ERR", "E"),
        ("QUALITY", "J"),
    ];

    #[test]
    fn synthetic_file_reads_back() {
        let d = read_sector(&build(&FULL, 3)).unwrap();
        assert_eq!(d.tic, 261136679);
        assert_eq!(d.sector, 1);
        assert_eq!(d.time, vec![1000.0, 1001.0, 1002.0]);
        assert_eq!(d.flux, vec![2.0, 4.0, 6.0]);
        assert_eq!(d.flux_err, vec![2.0, 4.0, 6.0]);
        assert_eq!(d.quality, vec![0, 4, 8]);
    }

    #[test]
    fn extra_columns_are_stepped_over() {
        let cols = [("A", "J"), FULL[0], ("B", "D"), FULL[1], FULL[2], FULL[3]];
        let d = read_sector(&build(&cols, 3)).unwrap();
        assert_eq!(d.time, vec![1000.0, 1001.0, 1002.0]);
        assert_eq!(d.quality, vec![0, 4, 8]);
    }

    #[test]
    fn truncated_fixture_is_rejected() {
        assert_eq!(read_sector(&FIXTURE[..5000]), Err(FitsError::Truncated));
        assert_eq!(
            read_sector(&FIXTURE[..FIXTURE.len() - 1]),
            Err(FitsError::Truncated)
        );
    }

    #[test]
    fn zero_bytes_are_not_fits() {
        assert_eq!(read_sector(&[0u8; 2880]), Err(FitsError::NotFits));
        assert_eq!(read_sector(&[]), Err(FitsError::NotFits));
    }

    #[test]
    fn missing_column_is_reported() {
        let cols = [FULL[0], FULL[2], FULL[3]];
        assert_eq!(
            read_sector(&build(&cols, 3)),
            Err(FitsError::MissingColumn("PDCSAP_FLUX"))
        );
    }

    /// Replaces the first card of `key` with `card` (padded to 80 bytes).
    fn patch(bytes: &mut [u8], key: &str, card: &[u8]) {
        let pos = bytes
            .as_chunks::<CARD>()
            .0
            .iter()
            .position(|c| c[..8].trim_ascii() == key.as_bytes())
            .unwrap();
        let mut c = card.to_vec();
        assert!(c.len() <= CARD);
        c.resize(CARD, b' ');
        bytes[pos * CARD..(pos + 1) * CARD].copy_from_slice(&c);
    }

    fn comments(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("COMMENT filler {i}")).collect()
    }

    fn with_cards(extra_primary: usize, extra_table: usize) -> Vec<u8> {
        let rows = 3;
        let src = build(&FULL, rows);
        let ext = src.len() - padded(rows * 20).unwrap();
        let data = src[ext..ext + rows * 20].to_vec();
        testutil::file_with_cards(
            261136679,
            1,
            &FULL,
            rows,
            data,
            &comments(extra_primary),
            &comments(extra_table),
        )
    }

    #[test]
    fn header_card_limit_exact_and_one_over() {
        let p = MAX_HEADER_CARDS - testutil::PRIMARY_CARDS;
        let t = MAX_HEADER_CARDS - testutil::table_cards(FULL.len());
        let at_limit = read_sector(&with_cards(p, t)).unwrap();
        assert_eq!(at_limit.time, vec![1000.0, 1001.0, 1002.0]);
        assert_eq!(
            read_sector(&with_cards(p + 1, 0)),
            Err(FitsError::HeaderTooLarge(MAX_HEADER_CARDS))
        );
        assert_eq!(
            read_sector(&with_cards(0, t + 1)),
            Err(FitsError::HeaderTooLarge(MAX_HEADER_CARDS))
        );
    }

    /// Many columns and many cards: before the header was indexed, each
    /// keyword lookup scanned every card.
    #[test]
    fn large_headers_are_fast() {
        let names: Vec<String> = (0..MAX_TFIELDS - FULL.len())
            .map(|i| format!("X{i}"))
            .collect();
        let mut cols: Vec<(&str, &str)> = names.iter().map(|n| (n.as_str(), "J")).collect();
        cols.extend(FULL);
        let row = 4 * (cols.len() - FULL.len()) + 20;
        let rows = 2;
        let fill = MAX_HEADER_CARDS - testutil::table_cards(cols.len());
        let make = |extra: usize| {
            testutil::file_with_cards(
                261136679,
                1,
                &cols,
                rows,
                vec![0; row * rows],
                &[],
                &comments(extra),
            )
        };
        let at_limit = make(fill);
        let start = std::time::Instant::now();
        assert_eq!(read_sector(&at_limit).unwrap().time.len(), rows);
        assert!(start.elapsed().as_millis() < 500, "{:?}", start.elapsed());

        let huge = make(1_000_000);
        let start = std::time::Instant::now();
        assert_eq!(
            read_sector(&huge),
            Err(FitsError::HeaderTooLarge(MAX_HEADER_CARDS))
        );
        assert!(start.elapsed().as_millis() < 500, "{:?}", start.elapsed());
    }

    #[test]
    fn counts_above_the_standard_limits_are_refused() {
        let mut f = build(&FULL, 3);
        patch(&mut f, "TFIELDS", b"TFIELDS =                 1000");
        assert_eq!(read_sector(&f), Err(FitsError::OutOfRange("TFIELDS")));
        let mut f = build(&FULL, 3);
        patch(&mut f, "TFIELDS", b"TFIELDS = 99999999999999999");
        assert_eq!(read_sector(&f), Err(FitsError::OutOfRange("TFIELDS")));
        let mut f = build(&FULL, 3);
        patch(&mut f, "NAXIS", b"NAXIS   =                 1000");
        assert_eq!(read_sector(&f), Err(FitsError::OutOfRange("NAXIS")));
    }

    #[test]
    fn row_count_is_checked_against_the_bytes_present() {
        // A huge NAXIS2 with real rows: the table is not in the file.
        let mut f = build(&FULL, 3);
        patch(&mut f, "NAXIS2", b"NAXIS2  =      100000000000000");
        assert_eq!(read_sector(&f), Err(FitsError::Truncated));
        // Zero-width rows make any row count fit in no bytes: refused
        // before anything is allocated for the rows.
        let mut f = build(&FULL, 3);
        patch(&mut f, "NAXIS1", b"NAXIS1  =                    0");
        patch(&mut f, "NAXIS2", b"NAXIS2  =  1000000000000000000");
        assert_eq!(read_sector(&f), Err(FitsError::NotFits));
    }

    #[test]
    fn column_format_in_errors_is_printable_and_short() {
        let mut f = build(&FULL, 3);
        let mut card = b"TFORM2  = '".to_vec();
        card.extend(b"\x1b]0;pwned\x07\x1b[2J\xc3\xa9\xff");
        card.extend(b"'");
        patch(&mut f, "TFORM2", &card);
        let err = read_sector(&f).unwrap_err();
        let msg = err.to_string();
        assert_eq!(
            err,
            FitsError::UnsupportedColumn("?]0;pwned??[2J??".into()),
            "{msg:?}"
        );
        assert!(msg.bytes().all(|b| b == b' ' || b.is_ascii_graphic()));

        let mut f = build(&FULL, 3);
        let long = format!("TFORM2  = '{}'", "Z".repeat(60));
        patch(&mut f, "TFORM2", long.as_bytes());
        let err = read_sector(&f).unwrap_err();
        let FitsError::UnsupportedColumn(shown) = &err else {
            panic!("{err:?}")
        };
        assert_eq!(shown.len(), MAX_SHOWN + 3);
        assert!(shown.ends_with("..."));
    }

    #[test]
    fn wrong_column_format_is_unsupported() {
        let cols = [FULL[0], ("PDCSAP_FLUX", "D"), FULL[2], FULL[3]];
        assert_eq!(
            read_sector(&build(&cols, 3)),
            Err(FitsError::UnsupportedColumn("1D".into()))
        );
    }
}

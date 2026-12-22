use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::ops::Range;
use std::process::ExitCode;

use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

const USAGE: &str = "usage: page_trial BLOCK_BYTES (4096, 16384 or 65536) < PAGE";
const MAGIC: [u8; 4] = *b"PGT1";
const BLOCK_SIZES: [usize; 3] = [4096, 16384, 65536];
const MAX_PAGE_BYTES: usize = 8 * 1024 * 1024;
const PAGE_HEADER_BYTES: usize = 12;
const OFFSET_BYTES: usize = 4;
const BLOCK_HEADER_BYTES: usize = 4;
const STORED: u8 = 0;
// Include the packed forest vertex stride as well as smaller index and texture strides.
const LAGS: [u8; 11] = [1, 2, 3, 4, 6, 8, 12, 16, 24, 32, 36];
// A parameter of 7 spends at least 8 bits per byte, so it can never beat a stored block.
const MAX_RICE_K: u8 = 6;
// Caps every code at 20 bits, which bounds decoder work and keeps BitWriter within u32.
const UNARY_LIMIT: u32 = 12;

fn main() -> ExitCode {
    let mut code = ExitCode::SUCCESS;
    let report = run().unwrap_or_else(|error| {
        code = ExitCode::FAILURE;
        json!({ "status": "error", "error": format!("{error:#}") })
    });
    if writeln!(io::stdout(), "{report}").is_err() {
        code = ExitCode::FAILURE;
    }
    code
}

fn run() -> Result<Value> {
    let block_bytes = parse_block_bytes(std::env::args_os().skip(1))?;
    let raw = read_page(io::stdin().lock())?;
    measure(&raw, block_bytes)
}

fn parse_block_bytes(mut arguments: impl Iterator<Item = OsString>) -> Result<usize> {
    let argument = arguments.next().context(USAGE)?;
    ensure!(arguments.next().is_none(), USAGE);
    BLOCK_SIZES
        .into_iter()
        .find(|size| argument == size.to_string().as_str())
        .context(USAGE)
}

fn read_page(input: impl Read) -> Result<Vec<u8>> {
    let mut raw = Vec::new();
    input
        .take(MAX_PAGE_BYTES as u64 + 1)
        .read_to_end(&mut raw)
        .context("failed to read stdin")?;
    ensure!(!raw.is_empty(), "input page is empty");
    ensure!(raw.len() <= MAX_PAGE_BYTES, "input page exceeds 8 MiB");
    Ok(raw)
}

fn measure(raw: &[u8], block_bytes: usize) -> Result<Value> {
    let encoded = encode_page(raw, block_bytes)?;
    let page = Page::parse(&encoded)?;
    ensure!(page.raw_bytes == raw.len(), "raw length mismatch");

    let block_count = page.block_count();
    let mut decoded = vec![0; raw.len()];
    let mut choices = BTreeMap::new();
    let mut stored_blocks = 0;
    let mut stored_payload = 0;
    let mut coded_payload = 0;
    for index in (0..block_count).rev() {
        let range = page.raw_range(index);
        let block = page.block(index)?;
        ensure!(block == raw[range.clone()], "block {index} mismatch");
        decoded[range].copy_from_slice(&block);

        let record = page.record(index)?;
        let payload = record.len() - BLOCK_HEADER_BYTES;
        let (lag, k) = (record[0], record[1]);
        if lag == STORED {
            stored_blocks += 1;
            stored_payload += payload;
        } else {
            *choices.entry((lag, k)).or_insert(0_usize) += 1;
            coded_payload += payload;
        }
    }
    ensure!(decoded == raw, "page mismatch");

    let offset_index = (block_count + 1) * OFFSET_BYTES;
    let block_headers = block_count * BLOCK_HEADER_BYTES;
    let metadata = PAGE_HEADER_BYTES + offset_index + block_headers;
    let total = metadata + stored_payload + coded_payload;
    ensure!(total == encoded.len(), "accounting mismatch");
    let difference = encoded.len() as i64 - raw.len() as i64;

    let mut predictors = Vec::new();
    for ((lag, k), blocks) in choices {
        predictors.push(json!({ "lag": lag, "rice_k": k, "blocks": blocks }));
    }

    Ok(json!({
        "status": "ok",
        "block_bytes": block_bytes,
        "decoded": { "bytes": decoded.len(), "blake3": digest(&decoded) },
        "encoded": { "bytes": encoded.len(), "blake3": digest(&encoded) },
        "blocks": {
            "total": block_count,
            "stored": stored_blocks,
            "coded": block_count - stored_blocks
        },
        "predictors": predictors,
        "accounting": {
            "raw_bytes": raw.len(),
            "stored_payload_bytes": stored_payload,
            "coded_payload_bytes": coded_payload,
            "coded_source_bytes": raw.len() - stored_payload,
            "metadata": {
                "page_header_bytes": PAGE_HEADER_BYTES,
                "offset_index_bytes": offset_index,
                "block_header_bytes": block_headers,
                "total_bytes": metadata
            },
            "encoded_total_bytes": total,
            "encoded_minus_raw_bytes": difference
        },
        "roundtrip_verified": true
    }))
}

fn digest(bytes: &[u8]) -> String {
    blake3::hash(bytes).to_hex().to_string()
}

fn check_sizes(raw_bytes: usize, block_bytes: usize) -> Result<()> {
    ensure!(BLOCK_SIZES.contains(&block_bytes), "invalid block size");
    let raw_size_is_valid = (1..=MAX_PAGE_BYTES).contains(&raw_bytes);
    ensure!(raw_size_is_valid, "invalid raw page size");
    Ok(())
}

fn encode_page(raw: &[u8], block_bytes: usize) -> Result<Vec<u8>> {
    check_sizes(raw.len(), block_bytes)?;
    let records = raw
        .chunks(block_bytes)
        .map(encode_block)
        .collect::<Result<Vec<_>>>()?;

    let mut encoded = MAGIC.to_vec();
    push_u32(&mut encoded, block_bytes)?;
    push_u32(&mut encoded, raw.len())?;
    let mut offset = PAGE_HEADER_BYTES + (records.len() + 1) * OFFSET_BYTES;
    push_u32(&mut encoded, offset)?;
    for record in &records {
        offset += record.len();
        push_u32(&mut encoded, offset)?;
    }
    for record in &records {
        encoded.extend_from_slice(record);
    }
    Ok(encoded)
}

fn push_u32(bytes: &mut Vec<u8>, value: usize) -> Result<()> {
    bytes.extend_from_slice(&u32::try_from(value)?.to_le_bytes());
    Ok(())
}

fn read_u32(bytes: &[u8], at: usize) -> Result<usize> {
    let field = bytes.get(at..at + 4).context("page is truncated")?;
    Ok(u32::from_le_bytes(field.try_into()?) as usize)
}

struct Page<'a> {
    bytes: &'a [u8],
    block_bytes: usize,
    raw_bytes: usize,
}

impl<'a> Page<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self> {
        ensure!(bytes.starts_with(&MAGIC), "invalid page magic");
        let page = Self {
            bytes,
            block_bytes: read_u32(bytes, 4)?,
            raw_bytes: read_u32(bytes, 8)?,
        };
        check_sizes(page.raw_bytes, page.block_bytes)?;

        let first = PAGE_HEADER_BYTES + (page.block_count() + 1) * OFFSET_BYTES;
        ensure!(page.offset(0)? == first, "invalid first block offset");
        for index in 0..page.block_count() {
            let longest = BLOCK_HEADER_BYTES + page.raw_range(index).len();
            let length = page.record(index)?.len();
            let valid = (BLOCK_HEADER_BYTES + 1..=longest).contains(&length);
            ensure!(valid, "invalid record length for block {index}");
        }
        let end = page.offset(page.block_count())?;
        ensure!(end == bytes.len(), "page length mismatch");
        Ok(page)
    }

    fn block_count(&self) -> usize {
        self.raw_bytes.div_ceil(self.block_bytes)
    }

    fn raw_range(&self, index: usize) -> Range<usize> {
        let start = index * self.block_bytes;
        start..self.raw_bytes.min(start + self.block_bytes)
    }

    fn offset(&self, index: usize) -> Result<usize> {
        read_u32(self.bytes, PAGE_HEADER_BYTES + index * OFFSET_BYTES)
    }

    fn record(&self, index: usize) -> Result<&'a [u8]> {
        ensure!(index < self.block_count(), "block index out of range");
        let range = self.offset(index)?..self.offset(index + 1)?;
        self.bytes.get(range).context("invalid block offsets")
    }

    fn block(&self, index: usize) -> Result<Vec<u8>> {
        let record = self.record(index)?;
        decode_block(record, self.raw_range(index).len())
    }
}

fn encode_block(raw: &[u8]) -> Result<Vec<u8>> {
    // Storing the length minus one lets a full 65536-byte block fit in u16.
    let last = raw.len().checked_sub(1).context("block is empty")?;
    let last = u16::try_from(last).context("block exceeds 65536 bytes")?;
    let (lag, k) = choose_coding(raw).unwrap_or((STORED, 0));
    let mut record = vec![lag, k];
    record.extend_from_slice(&last.to_le_bytes());
    if lag == STORED {
        record.extend_from_slice(raw);
        return Ok(record);
    }

    let mut writer = BitWriter::new(record);
    for position in 0..raw.len() {
        let (code, length) = rice_code(residual(raw, position, lag), k);
        writer.push(code, length);
    }
    Ok(writer.finish())
}

fn choose_coding(raw: &[u8]) -> Option<(u8, u8)> {
    let mut best = None;
    let mut best_bytes = raw.len();
    for lag in LAGS {
        let mut histogram = [0_usize; 256];
        for position in 0..raw.len() {
            histogram[usize::from(residual(raw, position, lag))] += 1;
        }
        for k in 0..=MAX_RICE_K {
            let mut bits = 0_usize;
            for (value, count) in (0..=u8::MAX).zip(histogram) {
                bits += count * rice_code(value, k).1 as usize;
            }
            let bytes = bits.div_ceil(8);
            if bytes < best_bytes {
                best_bytes = bytes;
                best = Some((lag, k));
            }
        }
    }
    best
}

fn decode_block(record: &[u8], expected: usize) -> Result<Vec<u8>> {
    let (&[lag, k, low, high], payload) = record
        .split_first_chunk::<BLOCK_HEADER_BYTES>()
        .context("block header is truncated")?;
    let raw_bytes = usize::from(u16::from_le_bytes([low, high])) + 1;
    ensure!(raw_bytes == expected, "block length mismatch");
    if lag == STORED {
        ensure!(k == 0, "stored block has a Rice parameter");
        ensure!(payload.len() == raw_bytes, "stored length mismatch");
        return Ok(payload.to_vec());
    }
    ensure!(LAGS.contains(&lag), "invalid predictor selector");
    ensure!(k <= MAX_RICE_K, "invalid Rice parameter");
    ensure!(payload.len() < raw_bytes, "coded block is not smaller");

    let mut reader = BitReader::new(payload);
    let mut raw = Vec::with_capacity(raw_bytes);
    for position in 0..raw_bytes {
        let predicted = prediction(&raw, position, lag);
        raw.push(restore(predicted, reader.rice(k)?));
    }
    reader.finish()?;
    Ok(raw)
}

fn prediction(raw: &[u8], position: usize, lag: u8) -> u8 {
    position
        .checked_sub(usize::from(lag))
        .map_or(0, |earlier| raw[earlier])
}

fn residual(raw: &[u8], position: usize, lag: u8) -> u8 {
    let predicted = prediction(raw, position, lag);
    let delta = raw[position].wrapping_sub(predicted) as i8;
    ((delta << 1) ^ (delta >> 7)) as u8
}

fn restore(predicted: u8, residual: u8) -> u8 {
    let delta = (residual >> 1) ^ 0_u8.wrapping_sub(residual & 1);
    predicted.wrapping_add(delta)
}

fn rice_code(value: u8, k: u8) -> (u32, u32) {
    let value = u32::from(value);
    let quotient = value >> k;
    if quotient >= UNARY_LIMIT {
        let ones = (1_u32 << UNARY_LIMIT) - 1;
        return (ones | (value << UNARY_LIMIT), UNARY_LIMIT + 8);
    }
    let ones = (1_u32 << quotient) - 1;
    let low = value - (quotient << k);
    let length = quotient + 1 + u32::from(k);
    (ones | (low << (quotient + 1)), length)
}

struct BitWriter {
    bytes: Vec<u8>,
    pending: u32,
    pending_bits: u32,
}

impl BitWriter {
    fn new(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            pending: 0,
            pending_bits: 0,
        }
    }

    fn push(&mut self, code: u32, length: u32) {
        self.pending |= code << self.pending_bits;
        self.pending_bits += length;
        while self.pending_bits >= 8 {
            self.bytes.push(self.pending as u8);
            self.pending >>= 8;
            self.pending_bits -= 8;
        }
    }

    fn finish(mut self) -> Vec<u8> {
        if self.pending_bits > 0 {
            self.bytes.push(self.pending as u8);
        }
        self.bytes
    }
}

struct BitReader<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> BitReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn bit(&mut self) -> Result<u32> {
        let byte = self
            .bytes
            .get(self.position / 8)
            .context("coded block is truncated")?;
        let bit = (byte >> (self.position % 8)) & 1;
        self.position += 1;
        Ok(u32::from(bit))
    }

    fn bits(&mut self, count: usize) -> Result<u32> {
        let mut value = 0;
        for shift in 0..count {
            value |= self.bit()? << shift;
        }
        Ok(value)
    }

    fn rice(&mut self, k: u8) -> Result<u8> {
        let mut quotient = 0;
        while quotient < UNARY_LIMIT && self.bit()? == 1 {
            quotient += 1;
        }
        let value = if quotient < UNARY_LIMIT {
            (quotient << k) | self.bits(usize::from(k))?
        } else {
            let value = self.bits(8)?;
            ensure!(value >> k >= UNARY_LIMIT, "noncanonical Rice escape");
            value
        };
        u8::try_from(value).context("Rice value exceeds one byte")
    }

    fn finish(mut self) -> Result<()> {
        let padding = self.bytes.len() * 8 - self.position;
        ensure!(padding < 8, "coded block has trailing bytes");
        ensure!(self.bits(padding)? == 0, "nonzero padding bits");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn counters(length: usize) -> Vec<u8> {
        (0..length)
            .map(|index| ((index / 4) as u32).to_le_bytes()[index % 4])
            .collect()
    }

    fn noise(length: usize) -> Vec<u8> {
        let mut bytes = vec![0; length];
        blake3::Hasher::new().finalize_xof().fill(&mut bytes);
        bytes
    }

    fn set_u32(bytes: &mut [u8], at: usize, value: u32) {
        bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }

    fn parse(arguments: &[&str]) -> Result<usize> {
        parse_block_bytes(arguments.iter().map(OsString::from))
    }

    #[test]
    fn accepts_only_listed_block_sizes() {
        for size in BLOCK_SIZES {
            let text = size.to_string();
            assert_eq!(parse(&[text.as_str()]).unwrap(), size);
        }
        for invalid in ["", "0", "4095", "+4096", "04096", "4096 ", "4k"] {
            assert!(parse(&[invalid]).is_err(), "{invalid:?}");
        }
        assert!(parse(&[]).is_err());
        assert!(parse(&["4096", "4096"]).is_err());
    }

    #[test]
    fn bounds_stream_input() {
        assert!(read_page(io::empty()).is_err());
        assert!(read_page(io::repeat(0)).is_err());
        let largest = io::repeat(0).take(MAX_PAGE_BYTES as u64);
        assert_eq!(read_page(largest).unwrap().len(), MAX_PAGE_BYTES);
    }

    #[test]
    fn writes_the_documented_layout() {
        let mut expected = b"PGT1".to_vec();
        for field in [4096_u32, 1, 20, 25, 0] {
            expected.extend_from_slice(&field.to_le_bytes());
        }
        expected.push(7);
        assert_eq!(encode_page(&[7], 4096).unwrap(), expected);
    }

    #[test]
    fn signed_wrap_and_escape_match_a_fixed_record() {
        let mut raw = [0; 64];
        raw[7] = 255;
        raw[13] = 128;
        raw[24] = 1;
        // Lag 1 and k 0 give 108 bits, including two 20-bit escapes at 13 and 14.
        let record = [
            1, 0, 63, 0, 0x80, 6, 0xff, 0xff, 0xff, 0xff, 0xff, 0, 0x16, 0, 0, 0, 0, 0,
        ];
        assert_eq!(decode_block(&record, raw.len()).unwrap(), raw);
        assert_eq!(encode_block(&raw).unwrap(), record);
    }

    #[test]
    fn rice_codes_restore_every_byte() {
        for k in 0..=MAX_RICE_K {
            let mut writer = BitWriter::new(Vec::new());
            for value in 0..=u8::MAX {
                let (code, length) = rice_code(value, k);
                assert!(length <= UNARY_LIMIT + 8);
                writer.push(code, length);
            }
            let bytes = writer.finish();
            let mut reader = BitReader::new(&bytes);
            for value in 0..=u8::MAX {
                assert_eq!(reader.rice(k).unwrap(), value);
            }
            reader.finish().unwrap();
        }
    }

    #[test]
    fn residuals_restore_every_delta() {
        for value in 0..=u8::MAX {
            let raw = [200, value];
            assert_eq!(restore(200, residual(&raw, 1, 1)), value);
        }
    }

    #[test]
    fn measures_edge_lengths() {
        for block_bytes in BLOCK_SIZES {
            let lengths = [1, 33, block_bytes - 1, block_bytes, block_bytes + 1];
            for length in lengths {
                for raw in [counters(length), noise(length)] {
                    let report = measure(&raw, block_bytes).unwrap();
                    let blocks = length.div_ceil(block_bytes);
                    assert_eq!(report["roundtrip_verified"], true);
                    assert_eq!(report["decoded"]["bytes"], length);
                    assert_eq!(report["blocks"]["total"], blocks);
                }
            }
        }
    }

    #[test]
    fn codes_a_full_maximum_block() {
        let raw = counters(65536);
        let record = encode_block(&raw).unwrap();
        assert_eq!(record[..4], [4, 0, 0xff, 0xff]);
        assert!(record.len() < raw.len());
        assert_eq!(decode_block(&record, raw.len()).unwrap(), raw);
    }

    #[test]
    fn predicts_repeated_packed_vertices() {
        let data = noise(36).repeat(128);
        let block = encode_block(&data).unwrap();
        assert_eq!(block[0], 36);
        assert_eq!(decode_block(&block, data.len()).unwrap(), data);
        let error = decode_block(&[1, 0, 255, 255, 0], 1).unwrap_err();
        assert_eq!(error.to_string(), "block length mismatch");
    }

    #[test]
    fn ties_choose_the_first_candidate() {
        let record = encode_block(&[0; 4096]).unwrap();
        assert_eq!(record[..4], [1, 0, 0xff, 0x0f]);
        assert_eq!(record[4..], [0; 512]);
    }

    #[test]
    fn encoding_is_deterministic() {
        let mut raw = counters(20000);
        raw.extend(noise(5000));
        let first = encode_page(&raw, 4096).unwrap();
        assert_eq!(first, encode_page(&raw, 4096).unwrap());
        let report = measure(&raw, 4096).unwrap().to_string();
        assert_eq!(report, measure(&raw, 4096).unwrap().to_string());
    }

    #[test]
    fn stores_incompressible_blocks() {
        let report = measure(&noise(2 * 4096), 4096).unwrap();
        assert_eq!(report["blocks"]["stored"], 2);
        assert_eq!(report["blocks"]["coded"], 0);
        assert_eq!(report["accounting"]["encoded_minus_raw_bytes"], 32);
    }

    #[test]
    fn decodes_each_block_alone_in_reverse() {
        let mut raw = counters(3 * 4096 + 100);
        raw[4096..8192].copy_from_slice(&noise(4096));
        let encoded = encode_page(&raw, 4096).unwrap();
        let page = Page::parse(&encoded).unwrap();
        let payload_start = page.offset(0).unwrap();
        for index in (0..page.block_count()).rev() {
            let start = page.offset(index).unwrap();
            let end = page.offset(index + 1).unwrap();
            let mut isolated = encoded.clone();
            isolated[payload_start..].fill(0xff);
            isolated[start..end].copy_from_slice(&encoded[start..end]);

            let view = Page::parse(&isolated).unwrap();
            let expected = &raw[page.raw_range(index)];
            assert_eq!(view.block(index).unwrap(), expected);
            for other in (0..page.block_count()).filter(|&other| other != index) {
                assert!(view.block(other).is_err());
            }
        }
        assert!(page.block(page.block_count()).is_err());
    }

    #[test]
    fn rejects_damaged_pages() {
        let encoded = encode_page(&counters(4096 + 9), 4096).unwrap();
        for length in 0..encoded.len() {
            assert!(Page::parse(&encoded[..length]).is_err());
        }
        let mut trailing = encoded.clone();
        trailing.push(0);
        assert!(Page::parse(&trailing).is_err());

        let fields = [
            (0, 0),
            (4, 4095),
            (8, 0),
            (8, 4096),
            (8, MAX_PAGE_BYTES as u32 + 1),
            (12, 0),
            (16, 0),
            (16, 24),
            (16, u32::MAX),
            (20, 0),
        ];
        for (at, value) in fields {
            let mut damaged = encoded.clone();
            set_u32(&mut damaged, at, value);
            assert!(Page::parse(&damaged).is_err(), "{at}: {value}");
        }
    }

    #[test]
    fn rejects_a_block_length_that_disagrees_with_the_page() {
        let mut encoded = encode_page(&counters(4096), 4096).unwrap();
        let start = Page::parse(&encoded).unwrap().offset(0).unwrap();
        encoded[start + 2] = 0xfe;
        let page = Page::parse(&encoded).unwrap();
        let error = page.block(0).unwrap_err();
        assert_eq!(error.to_string(), "block length mismatch");
    }

    #[test]
    fn rejects_invalid_block_records() {
        assert_eq!(decode_block(&[1, 0, 7, 0, 0], 8).unwrap(), [0; 8]);
        let cases: [(&[u8], usize, &str); 11] = [
            (&[0, 0, 0], 1, "block header is truncated"),
            (&[0, 1, 0, 0, 7], 1, "stored block has a Rice parameter"),
            (&[0, 0, 1, 0, 7], 2, "stored length mismatch"),
            (&[5, 0, 7, 0, 0], 8, "invalid predictor selector"),
            (&[1, 7, 7, 0, 0], 8, "invalid Rice parameter"),
            (&[1, 0, 0, 0, 0], 1, "coded block is not smaller"),
            (&[1, 0, 8, 0, 0], 9, "coded block is truncated"),
            (&[1, 0, 7, 0, 0, 0], 8, "coded block has trailing bytes"),
            (&[1, 0, 6, 0, 0x80], 7, "nonzero padding bits"),
            (&[1, 0, 7, 0, 0xff, 0x0f, 0], 8, "noncanonical Rice escape"),
            (&[1, 6, 7, 0, 0x0f, 0], 8, "Rice value exceeds one byte"),
        ];
        for (record, expected_len, expected) in cases {
            let error = decode_block(record, expected_len).unwrap_err();
            assert_eq!(error.to_string(), expected);
        }
    }
}

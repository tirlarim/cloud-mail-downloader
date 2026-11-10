//! Detect the observed unaligned duplication of the preceding 32 KiB.

use anyhow::{Result, ensure};
use std::{
    fs::File,
    os::unix::fs::FileExt,
    sync::atomic::{AtomicU64, Ordering},
};
use tokio_util::sync::CancellationToken;

pub const DUPLICATE_BYTES: usize = 32 * 1024;
pub const PROGRESS_MAX: u64 = 1_000_000;
const CHUNK: usize = 1024 * 1024;
const STRIDE: usize = 4096;
const ANCHOR: usize = 64;
const MARGIN: u64 = 64;
const MAX_RANGE: u64 = 2 * DUPLICATE_BYTES as u64 + 2 * MARGIN;
const MAX_NORMAL: usize = 64;
const MAX_LOW: usize = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Region {
    pub start: u64,
    pub end: u64,
}

#[derive(Debug, Default)]
pub(crate) struct Candidates {
    pub normal: Vec<Region>,
    pub low: Vec<Region>,
}

struct Run {
    start: u64,
    end: u64,
    constant: bool,
    value: u8,
}

fn equal_prefix(left: &[u8], right: &[u8]) -> usize {
    let len = left.len().min(right.len());
    let mut count = 0;
    while count + ANCHOR <= len && left[count..count + ANCHOR] == right[count..count + ANCHOR] {
        count += ANCHOR;
    }
    while count < len && left[count] == right[count] {
        count += 1;
    }
    count
}

fn constant(bytes: &[u8], value: u8) -> bool {
    let word = [value; ANCHOR];
    let mut chunks = bytes.chunks_exact(ANCHOR);
    chunks.all(|chunk| chunk == word) && chunks.remainder().iter().all(|&b| b == value)
}

impl Candidates {
    fn add(&mut self, run: Run, size: u64) {
        if run.end - run.start < DUPLICATE_BYTES as u64 {
            return;
        }
        let bank = if run.constant {
            &mut self.low
        } else {
            &mut self.normal
        };
        let limit = if run.constant { MAX_LOW } else { MAX_NORMAL };
        // A long constant run is usually legitimate. Probe its trailing edge
        // only, after ordinary candidates have failed to restore the checksum.
        let start = if run.constant || run.end - run.start > MAX_RANGE - 2 * MARGIN {
            run.end - DUPLICATE_BYTES as u64
        } else {
            run.start
        };
        let mut region = Region {
            start: start.saturating_sub(MARGIN),
            end: (run.end + MARGIN).min(size),
        };
        if let Some(existing) = bank.iter_mut().find(|r| {
            r.start <= region.end
                && region.start <= r.end
                && r.end.max(region.end) - r.start.min(region.start) <= MAX_RANGE
        }) {
            existing.start = existing.start.min(region.start);
            existing.end = existing.end.max(region.end);
        } else if bank.len() < limit {
            // Keep a strict per-request bound even for naturally periodic data.
            region.start = region.start.max(region.end.saturating_sub(MAX_RANGE));
            bank.push(region);
        }
    }
}

pub(crate) fn scan(
    file: &File,
    size: u64,
    cancel: &CancellationToken,
    progress: &AtomicU64,
) -> Result<Candidates> {
    let mut found = Candidates::default();
    let mut buffer = vec![0u8; CHUNK + 2 * DUPLICATE_BYTES];
    let mut carry = 0;
    let mut offset = 0u64;
    let mut open: Option<Run> = None;
    while offset < size {
        ensure!(!cancel.is_cancelled(), "Recovery paused");
        let count = (size - offset).min(CHUNK as u64) as usize;
        file.read_exact_at(&mut buffer[carry..carry + count], offset)?;
        let end = carry + count;
        let base = offset - carry as u64;
        let mut position = DUPLICATE_BYTES;
        if let Some(mut run) = open.take() {
            let start = (run.end - base) as usize;
            let matched = equal_prefix(
                &buffer[start..end],
                &buffer[start - DUPLICATE_BYTES..end - DUPLICATE_BYTES],
            );
            run.constant &= constant(&buffer[start..start + matched], run.value);
            run.end += matched as u64;
            position = start + matched;
            if position == end {
                open = Some(run);
            } else {
                found.add(run, size);
            }
        }
        while open.is_none() && position + ANCHOR <= end {
            // Anchor sampling is only a fast filter. Extend exact comparisons
            // in both directions to recover byte-accurate unaligned boundaries.
            let global = (base + position as u64).div_ceil(STRIDE as u64) * STRIDE as u64;
            position = (global - base) as usize;
            if position + ANCHOR > end {
                break;
            }
            if buffer[position..position + ANCHOR]
                != buffer[position - DUPLICATE_BYTES..position - DUPLICATE_BYTES + ANCHOR]
            {
                position += STRIDE;
                continue;
            }
            let mut start = position;
            while start > DUPLICATE_BYTES
                && buffer[start - 1] == buffer[start - DUPLICATE_BYTES - 1]
            {
                start -= 1;
            }
            let matched = equal_prefix(
                &buffer[position..end],
                &buffer[position - DUPLICATE_BYTES..end - DUPLICATE_BYTES],
            );
            let stop = position + matched;
            let run = Run {
                start: base + start as u64,
                end: base + stop as u64,
                constant: constant(&buffer[start..stop], buffer[start]),
                value: buffer[start],
            };
            if stop == end {
                open = Some(run);
            } else {
                found.add(run, size);
            }
            position = stop + 1;
        }
        offset += count as u64;
        progress.fetch_max(offset * 250_000 / size.max(1), Ordering::Relaxed);
        carry = end.min(2 * DUPLICATE_BYTES);
        buffer.copy_within(end - carry..end, 0);
    }
    if let Some(run) = open {
        found.add(run, size);
    }
    found.normal.sort_by_key(|r| r.start);
    found.low.sort_by_key(|r| r.start);
    Ok(found)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    pub(super) fn random_data(size: usize) -> Vec<u8> {
        let mut state = 0x9e3779b97f4a7c15u64;
        (0..size)
            .map(|_| {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state as u8
            })
            .collect()
    }

    #[test]
    fn finds_unaligned_and_cross_chunk_duplicates_with_separate_zero_priority() -> Result<()> {
        let mut data = random_data(4 * CHUNK);
        let damaged = [55_770, CHUNK - 17, 2 * CHUNK + 777];
        for &start in &damaged {
            data.copy_within(start - DUPLICATE_BYTES..start, start);
        }
        data[3 * CHUNK..3 * CHUNK + 100_000].fill(0);
        let mut file = tempfile::tempfile()?;
        file.write_all(&data)?;
        let result = scan(
            &file,
            data.len() as u64,
            &CancellationToken::new(),
            &AtomicU64::new(0),
        )?;
        for start in damaged {
            assert!(
                result
                    .normal
                    .iter()
                    .any(|r| r.start <= start as u64 && r.end >= (start + DUPLICATE_BYTES) as u64),
                "{start}: {result:?}"
            );
        }
        assert_eq!(result.low.len(), 1);
        assert!(result.low[0].end >= (3 * CHUNK + 100_000) as u64);
        let cancel = CancellationToken::new();
        cancel.cancel();
        assert!(scan(&file, data.len() as u64, &cancel, &AtomicU64::new(0)).is_err());
        Ok(())
    }

    #[test]
    fn long_zero_runs_have_a_bounded_trailing_probe() -> Result<()> {
        let file = tempfile::tempfile()?;
        file.set_len(5 * CHUNK as u64)?;
        let result = scan(
            &file,
            5 * CHUNK as u64,
            &CancellationToken::new(),
            &AtomicU64::new(0),
        )?;
        assert!(result.normal.is_empty());
        assert_eq!(result.low.len(), 1);
        assert!(result.low[0].end - result.low[0].start <= MAX_RANGE);
        Ok(())
    }
}

//! Any bytes as a capture, for the fuzz target `captures`, the replay of its corpus and the other tests: by the parsers alone,
//! as a few bytes may stand for more samples than a fuzzer has time for.

use sw_captures::saleae::binary::{Kind, RUNS_MAX, Runs, TIME_LEN, VOLTS_LEN};
use sw_captures::saleae::csv::{Columns, LINE_MAX, Lines};
use sw_captures::saleae::times::{Common, LEVELS_MAX, nanos};
use sw_captures::sigrok::{Bits, Metadata, Samples};
use sw_captures::zip::{self, End, Entry, LONG_END_LEN, TAIL_MAX, UNPACKED_STEP_MAX};
use ww_si::{Bytes, Count};

/// Most bytes that are unpacked of one file.
const UNPACKED_MAX: u64 = 4 << 20;

/// What was read of a file.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Seen {
    /// The parts of a ZIP file that unpacked whole.
    pub parts: usize,
    /// The digital samples in them.
    pub samples: usize,
    /// The runs of a binary export.
    pub runs: usize,
    /// The rows of a CSV export.
    pub rows: usize,
}

/// Reads `file` by each of the formats, in pieces of `size` bytes where it is read in pieces.
///
/// # Panics
///
/// When a parser gives more than it may or breaks its word: what the fuzzer looks for.
pub fn read(file: &[u8], size: usize) -> Seen {
    let (parts, samples) = session(file, size);
    Seen { parts, samples, runs: runs(file), rows: rows(file, size) }
}

/// The `len` bytes of `file` at `at`.
fn slice(file: &[u8], at: u64, len: u64) -> Option<&[u8]> {
    let [start, end] = [at, at.checked_add(len)?].map(usize::try_from);
    file.get(start.ok()?..end.ok()?)
}

/// The parts of a session file that unpack whole, and the digital samples in them.
fn session(file: &[u8], size: usize) -> (usize, usize) {
    let tail = file.len().saturating_sub(TAIL_MAX.get() as usize);
    let directory = match zip::end(&file[tail..]) {
        Ok(End::Here(directory)) => Some(directory),
        Ok(End::Long(at)) => slice(file, at.get(), LONG_END_LEN.get()).and_then(|bytes| zip::long_end(bytes).ok()),
        Err(_) => None,
    };
    let entries = directory.and_then(|directory| {
        let bytes = slice(file, directory.at.get(), directory.len.get())?;
        let entries = zip::entries(&directory, bytes).ok()?;
        assert_eq!(entries.len() as u64, directory.entries.get(), "as many as it says");
        Some(entries)
    });
    let entries = entries.unwrap_or_default();
    let mut room = UNPACKED_MAX;
    let parts: Vec<(&str, Vec<u8>)> = entries
        .iter()
        .filter_map(|entry| Some((entry.name.as_str(), unpacked(file, entry, size, &mut room)?)))
        .collect();
    let metadata = parts.iter().find(|(name, _)| *name == "metadata");
    let logic = metadata.and_then(|(_, text)| Metadata::read(text).ok()?.logic);
    let samples = logic.map_or(0, |logic| {
        let bits = Bits::of(&logic.lines);
        let chunks = parts.iter().filter(|(name, _)| name.starts_with(logic.file.as_str()));
        let mut samples = Samples::new(logic.unit, Count::new(u64::MAX));
        let (mut given, mut levels) = (0, Vec::new());
        for (_, bytes) in chunks {
            for piece in bytes.chunks(size) {
                samples.feed(piece, |sample| {
                    levels.clear();
                    bits.spread(sample, &mut levels);
                    assert_eq!(levels.len(), logic.lines.len(), "a level for each channel");
                    given += 1;
                });
            }
        }
        given
    });
    (parts.len(), samples)
}

/// What `entry` unpacks to, as far as there is `room`; `None` where it is damaged.
fn unpacked(file: &[u8], entry: &Entry, size: usize, room: &mut u64) -> Option<Vec<u8>> {
    let head = slice(file, entry.at.get(), zip::FILE_HEAD_LEN.get())?;
    let first = entry.first_byte(head).ok()?;
    let packed = slice(file, first.get(), entry.packed_len.get())?;
    let mut unpacker = entry.unpacker().ok()?;
    let (mut all, mut piece, mut used) = (Vec::new(), Vec::new(), 0);
    loop {
        let end = packed.len().min(used + size);
        let taken = unpacker.step(&packed[used..end], &mut piece).ok()?.get() as usize;
        assert!(piece.len() <= UNPACKED_STEP_MAX.get() as usize, "{} bytes in a step", piece.len());
        assert!(taken <= end - used, "{taken} bytes taken of {}", end - used);
        used += taken;
        all.extend_from_slice(&piece);
        assert_eq!(all.len() as u64 + unpacker.left().get(), entry.len.get(), "no byte is lost");
        *room = room.checked_sub(piece.len() as u64)?;
        if taken == 0 && piece.is_empty() {
            break;
        }
    }
    unpacker.finish().ok()?;
    Some(all)
}

/// The runs of a binary export.
fn runs(file: &[u8]) -> usize {
    let head = &file[..file.len().min(16)];
    let Ok(mut runs) = Runs::new(head, Bytes::new(file.len() as u64)) else {
        return 0;
    };
    while let Some((at, len)) = runs.wants() {
        let bytes = slice(file, at.get(), len.get()).expect("it wants bytes of the file");
        if runs.take(bytes).is_err() {
            return 0;
        }
    }
    let unit = match runs.kind() {
        Kind::Digital => TIME_LEN,
        Kind::Analog => VOLTS_LEN,
    };
    for run in runs.found() {
        let items = slice(file, run.at.get(), run.items.get() * unit.get());
        assert!(items.is_some(), "{run:?} is behind the end of {} bytes", file.len());
    }
    assert!(runs.found().len() as u64 <= RUNS_MAX.get(), "{} runs", runs.found().len());
    let mut common = Common::default();
    for at in runs.found().iter().flat_map(|run| [Some(run.begin), run.end]).flatten().filter_map(nanos) {
        common.change(at);
    }
    check_grid(&common, 1);
    runs.found().len()
}

/// The rows of a CSV export, read in pieces of `size` bytes.
fn rows(file: &[u8], size: usize) -> usize {
    let mut first: Vec<String> = Vec::new();
    let mut lines = Lines::default();
    each_line(&mut lines, file, size, |line| {
        if first.len() < 2 {
            first.push(line.to_owned());
        }
    });
    let mut first = first.iter().map(String::as_str);
    let Ok(columns) = Columns::read(first.next().unwrap_or_default(), first.next().unwrap_or_default()) else {
        return 0;
    };
    let (mut common, mut rows) = (Common::default(), 0);
    let (mut levels, mut volts) = (Vec::new(), Vec::new());
    each_line(&mut Lines::default(), file, size, |line| {
        levels.clear();
        volts.clear();
        let (at, values) = if columns.is_digital {
            (columns.levels(line, &mut levels), levels.len())
        } else {
            (columns.volts(line, &mut volts), volts.len())
        };
        if let Some(at) = at {
            assert_eq!(values, columns.names.len(), "a value for each channel");
            common.change(at);
            rows += 1;
        }
    });
    check_grid(&common, columns.names.len() as u32);
    rows
}

fn each_line(lines: &mut Lines, file: &[u8], size: usize, mut each: impl FnMut(&str)) {
    let mut left = file;
    while !left.is_empty() {
        let (piece, rest) = left.split_at(size.min(left.len()));
        left = rest;
        lines.feed(piece, rest.is_empty(), |line| {
            // a byte that is no text becomes a letter of three
            assert!(line.len() <= LINE_MAX.get() as usize * 3, "a line of {} bytes", line.len());
            each(line);
        });
    }
}

/// The grid of any times has no more levels than a lane may have.
fn check_grid(common: &Common, channels: u32) {
    let grid = common.grid(Count::new(channels));
    let levels = u128::from(grid.at(common.length()).get()) * u128::from(channels);
    assert!(levels <= u128::from(LEVELS_MAX) + u128::from(channels), "{levels} levels on {grid:?}");
}

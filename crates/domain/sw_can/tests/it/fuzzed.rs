//! What the fuzz target `can_log` does with its input, and the replay of its corpus.

use sw_can::log::{Candump, LogLines, format_of, reader};

/// Reads `data` as a log of its own format, and as one of candump whatever it is; how many frames candump's reader found.
pub fn read(data: &[u8]) -> usize {
    if let Some(mut lines) = format_of(data).and_then(reader) {
        frames(&mut *lines, data);
    }
    frames(&mut Candump, data)
}

fn frames(lines: &mut dyn LogLines, data: &[u8]) -> usize {
    let frames = data.split(|byte| *byte == b'\n').filter_map(|line| lines.line(line).ok().flatten());
    frames
        .inspect(|logged| assert_eq!(sw_can::check(&logged.frame), Ok(()), "a bus carries what is read"))
        .count()
}

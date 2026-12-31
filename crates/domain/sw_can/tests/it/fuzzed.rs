//! What the fuzz target `can_log` does with its input, and the replay of its corpus.

use sw_can::log::{Candump, Event, LineCutter, LogLines, LostLines, captured, format_of, reader};

/// Reads `data` as a log of its own format, as one of candump and as a captured packet, whatever it is; how many frames
/// candump's reader found.
pub fn read(data: &[u8]) -> usize {
    if let Some(format) = format_of(data) {
        frames(&mut *reader(format), data);
    }
    if let Ok(event) = captured(data) {
        carried(&event);
    }
    frames(&mut Candump, data)
}

/// How many frames `lines` finds in `data`, which is the same whatever pieces it comes in.
fn frames(lines: &mut dyn LogLines, data: &[u8]) -> usize {
    let (mut cutter, mut lost, mut frames) = (LineCutter::default(), LostLines::default(), 0);
    let mut each = |number, line: &[u8]| match lines.line(line) {
        Ok(logged) => frames += usize::from(logged.is_some_and(|logged| carried(&logged.event))),
        Err(fault) => lost.add(number, fault),
    };
    let (first, rest) = data.split_at(data.len() / 3);
    cutter.feed(first, &mut each);
    cutter.feed(rest, &mut each);
    cutter.end(&mut each);
    assert!(lost.sentences().len() <= 21, "the lines told have a limit");
    frames
}

/// Whether `event` is a frame, which a bus carries then.
fn carried(event: &Event) -> bool {
    let Event::Frame { frame, .. } = event else { return false };
    assert_eq!(sw_can::check(frame), Ok(()), "a bus carries what is read");
    true
}

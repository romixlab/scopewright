//! Received bytes as a Unix terminal marks them with `PARMRK`, so that a line error is seen: `FF 00 x` for the byte `x`
//! with an error, `FF 00 00` for a break, `FF FF` for the byte FF.

/// The byte that starts a mark.
const MARK: u8 = 0xFF;

/// Reads marked bytes, whose marks may be split between two reads.
#[derive(Debug, Default)]
pub(crate) struct Marked(State);

#[derive(Debug, Default, Clone, Copy)]
enum State {
    #[default]
    Plain,
    /// After FF.
    Mark,
    /// After FF 00.
    Error,
}

/// What arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrived {
    /// A byte.
    Byte(u8),
    /// A byte with a parity or framing error; 0 for a break.
    Bad(u8),
}

impl Marked {
    /// What `byte` ends; `None` inside a mark.
    pub(crate) fn take(&mut self, byte: u8) -> Option<Arrived> {
        let (next, arrived) = match (self.0, byte) {
            (State::Plain, MARK) => (State::Mark, None),
            (State::Mark, 0) => (State::Error, None),
            // FF FF, and what no driver sends
            (State::Plain | State::Mark, byte) => (State::Plain, Some(Arrived::Byte(byte))),
            (State::Error, byte) => (State::Plain, Some(Arrived::Bad(byte))),
        };
        self.0 = next;
        arrived
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_are_read_across_reads() {
        let mut marked = Marked::default();
        let bytes = [b'a', 0xFF, 0xFF, 0xFF, 0x00, b'x', 0xFF, 0x00, 0x00, 0x00];
        let read: Vec<Arrived> = bytes.into_iter().filter_map(|byte| marked.take(byte)).collect();
        assert_eq!(
            read,
            [
                Arrived::Byte(b'a'),
                Arrived::Byte(0xFF),
                Arrived::Bad(b'x'),
                Arrived::Bad(0),
                Arrived::Byte(0)
            ]
        );
    }
}

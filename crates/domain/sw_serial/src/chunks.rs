//! Received bytes cut into chunks: a chunk ends on a silence, when it is full, on a line error, and once it is
//! [CHUNK_AGE_MAX] old, so that a line that never rests is seen as it comes.
//!
//! A PC learns when it read bytes, not when each arrived. So a chunk ends when its last byte was read, and its first byte
//! stands the time of its characters earlier, but never before the chunk ahead of it ended.

use crate::marked::Arrived;
use ww_si::units::Char;
use ww_si::{Count, Micros, Nanos};
use ww_uart::{Parity, RxFlags, UART_CHUNK_MAX, UartConfig};

/// The shortest silence that ends a chunk: a shorter one cannot be told from the pauses of the system.
const IDLE_MIN: Micros<u64> = Micros::new(1_000);

/// The age at which a chunk ends although bytes still come.
const CHUNK_AGE_MAX: Micros<u64> = Micros::new(20_000);

/// Received bytes that came back to back.
#[derive(Debug, Clone)]
pub(crate) struct Chunk {
    /// When its first byte arrived, on the port's clock.
    pub(crate) at: Micros<u64>,
    /// When its last byte arrived.
    pub(crate) end: Micros<u64>,
    /// The line error it ends with.
    pub(crate) flags: Option<RxFlags>,
    /// The bytes, at least one and at most [UART_CHUNK_MAX].
    pub(crate) bytes: Vec<u8>,
}

/// How a line's bytes are cut and timed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Timing {
    /// The time of one character.
    char: Nanos<u64>,
    /// The silence that ends a chunk.
    pub(crate) idle: Micros<u64>,
    /// Whether characters have a parity bit, so that an error is one of parity.
    has_parity: bool,
}

impl Timing {
    /// The timing of a line at `config` that runs at `baud`.
    pub(crate) fn of(config: &UartConfig, baud: u32) -> Self {
        // a setting this app does not know was refused before
        let bits = config.frame_len().map_or(10, |bits| u64::from(bits.get()));
        let char = Nanos::new(bits * 1_000_000_000 / u64::from(baud.max(1)));
        let chars: Count<Char, u8> = config.idle_chars;
        let idle = Micros::new(char.get() * u64::from(chars.get().max(1)) / 1_000);
        Self {
            char,
            idle: idle.max(IDLE_MIN),
            has_parity: config.parity != Parity::None,
        }
    }
}

/// Cuts what a port receives into chunks.
#[derive(Debug)]
pub(crate) struct Chunker {
    timing: Timing,
    filling: Option<Chunk>,
    /// When the last chunk ended.
    ended: Micros<u64>,
}

impl Chunker {
    pub(crate) const fn new(timing: Timing) -> Self {
        Self { timing, filling: None, ended: Micros::new(0) }
    }

    /// Cuts by `timing` from now on.
    pub(crate) const fn set(&mut self, timing: Timing) {
        self.timing = timing;
    }

    /// The silence after which [Self::rest] ends the chunk; `None` while none is filling.
    pub(crate) fn waits(&self) -> Option<Micros<u64>> {
        self.filling.as_ref().map(|_| self.timing.idle)
    }

    /// Takes `arrived`, read at `now`; gives each chunk that ended to `out`.
    pub(crate) fn take(&mut self, now: Micros<u64>, arrived: &[Arrived], mut out: impl FnMut(Chunk)) {
        if self
            .filling
            .as_ref()
            .is_some_and(|chunk| now.get().saturating_sub(chunk.end.get()) > self.timing.idle.get())
        {
            self.rest(&mut out);
        }
        let gaps = u64::try_from(arrived.len()).unwrap_or(u64::MAX).saturating_sub(1);
        let ahead = gaps.saturating_mul(self.timing.char.get()) / 1_000;
        let first = now.get().saturating_sub(ahead).max(self.ends().get()).min(now.get());
        for (nth, arrived) in (0_u64..).zip(arrived) {
            let at = Micros::new(first + (now.get() - first) * nth / gaps.max(1));
            let (byte, flags) = match *arrived {
                Arrived::Byte(byte) => (byte, None),
                Arrived::Bad(byte) => (byte, Some(self.flags(byte))),
            };
            let chunk = self.filling.get_or_insert_with(|| Chunk { at, end: at, flags: None, bytes: Vec::new() });
            chunk.bytes.push(byte);
            chunk.end = at;
            chunk.flags = flags;
            if chunk.flags.is_some() || chunk.bytes.len() >= usize::from(UART_CHUNK_MAX.get()) {
                self.rest(&mut out);
            }
        }
        if self
            .filling
            .as_ref()
            .is_some_and(|chunk| now.get().saturating_sub(chunk.at.get()) >= CHUNK_AGE_MAX.get())
        {
            self.rest(&mut out);
        }
    }

    /// The line rests, or closes: the chunk filling ends.
    pub(crate) fn rest(&mut self, mut out: impl FnMut(Chunk)) {
        if let Some(chunk) = self.filling.take() {
            self.ended = chunk.end;
            out(chunk);
        }
    }
    /// When the last byte so far arrived.
    fn ends(&self) -> Micros<u64> {
        self.filling.as_ref().map_or(self.ended, |chunk| chunk.end)
    }

    /// The error of a bad `byte`: a driver tells a break as 0, and does not tell parity and framing apart.
    fn flags(&self, byte: u8) -> RxFlags {
        let is_break = byte == 0;
        RxFlags {
            parity_error: !is_break && self.timing.has_parity,
            framing_error: !is_break && !self.timing.has_parity,
            overrun: false,
            break_detected: is_break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Baud;
    use ww_uart::{DataBits, Mode, StopBits};

    /// A line at 10 000 Bd, 8N1: 1 ms a character, 2 ms of silence end a chunk.
    fn chunker(parity: Parity) -> Chunker {
        let config = UartConfig {
            baud_rate: Baud::base(10_000_u32),
            data_bits: DataBits::Eight,
            parity,
            stop_bits: StopBits::Stop1,
            mode: Mode::Asynchronous,
            prevent_back_feed: false,
            io_level: None,
            idle_chars: Count::new(2),
        };
        Chunker::new(Timing::of(&config, 10_000))
    }

    fn ms(ms: u64) -> Micros<u64> {
        Micros::new(ms * 1_000)
    }

    fn bytes(text: &[u8]) -> Vec<Arrived> {
        text.iter().map(|byte| Arrived::Byte(*byte)).collect()
    }

    /// The chunks as start and end in ms, and text.
    fn cut(chunks: &[Chunk]) -> Vec<(u64, u64, String)> {
        let ms = |at: Micros<u64>| at.get() / 1_000;
        let text = |chunk: &Chunk| String::from_utf8_lossy(&chunk.bytes).into_owned();
        chunks.iter().map(|chunk| (ms(chunk.at), ms(chunk.end), text(chunk))).collect()
    }

    #[test]
    fn a_silence_ends_a_chunk_that_starts_when_its_first_byte_came() {
        let (mut chunker, mut out) = (chunker(Parity::None), Vec::new());
        chunker.take(ms(100), &bytes(b"abc"), |chunk| out.push(chunk));
        chunker.take(ms(102), &bytes(b"de"), |chunk| out.push(chunk));
        assert!(out.is_empty(), "the bytes came back to back");
        assert_eq!(chunker.waits(), Some(ms(2)));
        chunker.take(ms(110), &bytes(b"f"), |chunk| out.push(chunk));
        chunker.rest(|chunk| out.push(chunk));
        assert_eq!(cut(&out), [(98, 102, "abcde".to_owned()), (110, 110, "f".to_owned())]);
        assert_eq!(chunker.waits(), None);
    }

    #[test]
    fn a_chunk_never_starts_before_the_one_ahead_ended() {
        let (mut chunker, mut out) = (chunker(Parity::None), Vec::new());
        chunker.take(ms(100), &bytes(b"a"), |chunk| out.push(chunk));
        // ten characters of 1 ms read 5 ms later: the sender or an adapter was faster than the line says
        chunker.take(ms(105), &bytes(b"0123456789"), |chunk| out.push(chunk));
        chunker.rest(|chunk| out.push(chunk));
        assert_eq!(cut(&out), [(100, 100, "a".to_owned()), (100, 105, "0123456789".to_owned())]);
    }

    #[test]
    fn a_line_that_never_rests_is_cut_by_size_and_by_age() {
        let (mut chunker, mut out) = (chunker(Parity::None), Vec::new());
        chunker.take(ms(1_000), &bytes(&[b'x'; 600]), |chunk| out.push(chunk));
        let sizes: Vec<usize> = out.iter().map(|chunk| chunk.bytes.len()).collect();
        assert_eq!(sizes, [512, 88], "full at 512, and the rest is older than 20 ms");
    }

    #[test]
    fn a_line_error_ends_a_chunk_and_says_what_it_was() {
        let (mut chunker, mut out) = (chunker(Parity::Even), Vec::new());
        chunker.take(ms(50), &[Arrived::Byte(b'a'), Arrived::Bad(b'b'), Arrived::Bad(0), Arrived::Byte(b'c')], |chunk| {
            out.push(chunk)
        });
        let flags: Vec<(bool, bool)> = out
            .iter()
            .filter_map(|chunk| chunk.flags.as_ref())
            .map(|flags| (flags.parity_error, flags.break_detected))
            .collect();
        assert_eq!(flags, [(true, false), (false, true)]);
        assert_eq!(out[0].bytes, b"ab");
    }
}

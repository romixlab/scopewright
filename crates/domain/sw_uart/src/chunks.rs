//! A port's received chunks as spans on its `rx` track (UART-2): each from its first byte to its last. The device's
//! measure of the last byte sets the end where it gives one; else the bytes are a character time apart on the line
//! the port was last set to, or on [default_config] before the session set it, and the end is marked estimated.

use crate::line::default_config;
use crate::timing::{ChunkTimes, char_time};
use std::sync::Arc;
use sw_capture::Tick;
use sw_device_capture::{End, Extent};
use ww_api::prelude::DeserializeShrinkWrapOwned as _;
use ww_si::{Count, Nanos, Overflow, Prefix, Rounding};
use ww_uart::{RxChunkOwned, RxFlags, Second, UartConfig};

/// Most bytes of a chunk its [text] shows; the rest is cut with an ellipsis.
pub const TEXT_BYTES_MAX: usize = 64;

/// The digits of a byte shown as `\xNN`.
const HEX_DIGITS: [char; 16] = ['0', '1', '2', '3', '4', '5', '6', '7', '8', '9', 'a', 'b', 'c', 'd', 'e', 'f'];

/// The longest a chunk lasts: a measured end further from its first byte is taken for a garbled one. 512 bytes of 12
/// bits at 300 Bd take 20.5 s.
pub const CHUNK_SPAN_MAX: Nanos<i64> = Nanos::new(30_000_000_000);

/// The line a port was last set to, as far as the session saw; `None` before it set the line.
pub type LineNow = Arc<dyn Fn() -> Option<UartConfig> + Send + Sync>;

/// The extent of the chunks of a port's `rx`, on the line `line` tells.
#[must_use]
pub fn rx_extent(line: LineNow) -> Extent {
    Extent::new(move |item, head, start| {
        let config = line().unwrap_or_else(default_config);
        chunk_end(item, head, start, &config)
    })
}

/// Where the chunk `item`, whose first byte the device took at `head` and which starts at `start`, ends on `line`;
/// `None` for bytes that are no chunk, or no end on a line without a character time.
#[must_use]
pub fn chunk_end(item: &[u8], head: Option<&Second>, start: Tick, line: &UartConfig) -> Option<End> {
    let chunk = RxChunkOwned::from_ww_bytes_owned(item).ok()?;
    let len = Count::new(u32::try_from(chunk.bytes.len()).ok()?);
    if len.get() <= 1 {
        return Some(End { at: start, estimated: false });
    }
    let measured = head.zip(chunk.end.as_ref()).and_then(|(head, end)| spread(head, end));
    if let Some(spread) = measured {
        return Some(End { at: Tick(start.0.checked_add(spread.get())?), estimated: false });
    }
    let times = ChunkTimes::new(start, None, len, char_time(line)?);
    Some(End { at: times.last()?, estimated: true })
}

/// How long after the head time `first` the device time `end` lies. The client unwrapped the head time, the end is as
/// the device sent it, so both are taken modulo the end's storage: 32 bits where the end fits them. `None` past
/// [CHUNK_SPAN_MAX] or for a time that does not convert.
#[must_use]
pub fn spread(first: &Second, end: &Second) -> Option<Nanos<i64>> {
    let prefix = end.prefix;
    let raw = end.to_in::<u64>(prefix, Rounding::Truncate, Overflow::Checked)?;
    let units = match u32::try_from(raw) {
        Ok(raw) => u64::from(raw.wrapping_sub(first.to_in::<u32>(prefix, Rounding::Truncate, Overflow::Wrap)?)),
        Err(_) => raw.wrapping_sub(first.to_in::<u64>(prefix, Rounding::Truncate, Overflow::Wrap)?),
    };
    let spread = Second::new(prefix, units).to_in::<i64>(Prefix::Nano, Rounding::NearestEven, Overflow::Checked)?;
    (spread <= CHUNK_SPAN_MAX.get()).then_some(Nanos::new(spread))
}

/// `bytes` as text: printable ASCII as it is, `\r`, `\n` and `\t` escaped, any other byte as `\xNN`; cut after
/// [TEXT_BYTES_MAX] bytes.
#[must_use]
pub fn text(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().min(TEXT_BYTES_MAX));
    for byte in bytes.iter().take(TEXT_BYTES_MAX) {
        match byte {
            b'\r' => text.push_str("\\r"),
            b'\n' => text.push_str("\\n"),
            b'\t' => text.push_str("\\t"),
            b'\\' => text.push_str("\\\\"),
            0x20..0x7f => text.push(char::from(*byte)),
            _ => {
                text.push_str("\\x");
                text.extend([HEX_DIGITS[usize::from(byte >> 4)], HEX_DIGITS[usize::from(byte & 0x0f)]]);
            }
        }
    }
    if bytes.len() > TEXT_BYTES_MAX {
        text.push('…');
    }
    text
}

/// The names of the line errors `flags` holds: "parity", "framing", "overrun", "break".
#[must_use]
pub fn errors(flags: &RxFlags) -> Vec<&'static str> {
    let named = [
        (flags.parity_error, "parity"),
        (flags.framing_error, "framing"),
        (flags.overrun, "overrun"),
        (flags.break_detected, "break"),
    ];
    named.into_iter().filter_map(|(set, name)| set.then_some(name)).collect()
}

#[cfg(test)]
mod tests {
    use super::{TEXT_BYTES_MAX, chunk_end, errors, spread, text};
    use crate::line::default_config;
    use sw_capture::Tick;
    use sw_device_capture::End;
    use ww_api::prelude::{MaxLen, SerializeShrinkWrapOwned as _};
    use ww_si::{Baud, Nanos};
    use ww_uart::{RxChunkOwned, RxFlags, Second, UartConfig};

    #[test]
    fn bytes_as_text_and_errors_by_name() {
        assert_eq!(text(b"ok\r\n\x00\\"), "ok\\r\\n\\x00\\\\");
        let long = text(&[b'a'; TEXT_BYTES_MAX + 1]);
        assert_eq!((long.len(), long.ends_with('…')), (TEXT_BYTES_MAX + '…'.len_utf8(), true));
        let flags = RxFlags {
            parity_error: false,
            framing_error: true,
            overrun: false,
            break_detected: true,
        };
        assert_eq!(errors(&flags), ["framing", "break"]);
    }

    fn chunk(bytes: &[u8], end: Option<Second>) -> Vec<u8> {
        let bytes = MaxLen::new(bytes.to_vec()).expect("a short chunk");
        RxChunkOwned { end, flags: None, bytes }.to_ww_bytes_owned().expect("a chunk encodes")
    }

    #[test]
    fn a_measured_end_is_the_chunks_end() {
        let item = chunk(b"abc", Some(Second::micro(1_300_u32)));
        let end = chunk_end(&item, Some(&Second::micro(1_000_u32)), Tick(5_000), &default_config());
        assert_eq!(end, Some(End { at: Tick(305_000), estimated: false }));
    }

    #[test]
    fn a_measured_end_past_a_wrap_of_its_counter() {
        let head = Second::micro(u64::from(u32::MAX) + 1 - 100);
        assert_eq!(spread(&head, &Second::micro(200_u32)), Some(Nanos::new(300_000)), "300 µs across the wrap");
        assert_eq!(spread(&Second::micro(1_000_u32), &Second::micro(500_u32)), None, "a wrap away is garbled");
    }

    #[test]
    fn without_a_measured_end_the_bytes_are_a_character_apart() {
        let item = chunk(b"abc", None);
        let end = chunk_end(&item, Some(&Second::micro(1_000_u32)), Tick(0), &default_config());
        assert_eq!(end, Some(End { at: Tick(2 * 86_805), estimated: true }), "two characters at 115 200 Bd 8N1");
        let slow = UartConfig { baud_rate: Baud::base(9_600u32), ..default_config() };
        let end = chunk_end(&item, None, Tick(0), &slow);
        assert_eq!(end, Some(End { at: Tick(2 * 1_041_666), estimated: true }), "two characters at 9 600 Bd");
        assert_eq!(chunk_end(&chunk(b"a", None), None, Tick(9), &slow), Some(End { at: Tick(9), estimated: false }));
        assert_eq!(chunk_end(b"\xff", None, Tick(9), &slow), None, "no chunk");
    }
}

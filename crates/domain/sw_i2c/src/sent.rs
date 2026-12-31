//! A transaction read back from its bus's I2C track: from the one line a page of `capture.items` has for it, and as the
//! transaction that sends the same again (I2C-4).

use crate::text::parse_address;
use sw_items::i2c::{I2cCallOwned, I2cOutcomeOwned, I2cPartOwned};
use sw_library_api::{I2cTransactionKindOwned, I2cTransactionOwned};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Nanos};

/// The transaction that `line` tells as [ItemText::line](sw_item_text::ItemText::line) writes it, from `start` to `end`.
///
/// `None` for a line that does not tell all of it: one of a transaction the bus failed, whose error the line leaves out,
/// or of a later version. The item's payload has it then.
pub fn call_of_line(line: &str, start: Nanos<i64>, end: Nanos<i64>) -> Option<I2cCallOwned> {
    let (moved, outcome) = match line.split_once(": ") {
        Some((moved, said)) => (moved, outcome_of(said)?),
        None => (line, I2cOutcomeOwned::Done),
    };
    let mut words = moved.split_whitespace();
    let addr = parse_address(words.next()?).ok()?;
    let mut parts: Vec<(&str, Vec<&str>)> = Vec::new();
    for word in words {
        if matches!(word, "W" | "R") {
            parts.push((word, Vec::new()));
        } else {
            parts.last_mut()?.1.push(word);
        }
    }
    let parts = parts.iter().map(|(way, words)| part_of(way, words)).collect::<Option<Vec<_>>>()?;
    Some(I2cCallOwned { start, end, addr, parts: MaxLen::new(parts).ok()?, outcome })
}

/// The part that `W` or `R`, `way`, and the `words` behind it tell.
fn part_of(way: &str, words: &[&str]) -> Option<I2cPartOwned> {
    if way == "W" {
        return Some(I2cPartOwned::Write { data: MaxLen::new(bytes_of(words)?).ok()? });
    }
    if let [asked] = words
        && let Some(asked) = asked.strip_prefix('×')
    {
        let len = Bytes::new(asked.parse().ok()?);
        return Some(I2cPartOwned::Read { len, data: MaxLen::default() });
    }
    let data = bytes_of(words)?;
    Some(I2cPartOwned::Read {
        len: Bytes::new(u16::try_from(data.len()).ok()?),
        data: MaxLen::new(data).ok()?,
    })
}

fn bytes_of(words: &[&str]) -> Option<Vec<u8>> {
    words.iter().map(|word| u8::from_str_radix(word, 16).ok()).collect()
}

/// The outcome that `said` tells whole, as [i2c_outcome_text](sw_item_text::i2c_outcome_text) writes it. The part of a NACK on an address is not
/// in it, so that is the first one.
fn outcome_of(said: &str) -> Option<I2cOutcomeOwned> {
    match said {
        "NACK on the address" => return Some(I2cOutcomeOwned::Nack { part: 0, byte: Some(0) }),
        "NACK" => return Some(I2cOutcomeOwned::Nack { part: 0, byte: None }),
        _ => {}
    }
    let (byte, part) = said.strip_prefix("NACK on byte ")?.split_once(" of part ")?;
    let part = part.parse::<u8>().ok()?.checked_sub(1)?;
    Some(I2cOutcomeOwned::Nack { part, byte: Some(byte.parse().ok()?) })
}

/// The transaction that sends the same as `call` did, without a name.
///
/// `None` when a list keeps no such transaction: it has more parts than a write and a read, or more bytes.
pub fn again(call: &I2cCallOwned) -> Option<I2cTransactionOwned> {
    let kind = match call.parts.as_slice() {
        [I2cPartOwned::Write { data }] => I2cTransactionKindOwned::Write { data: MaxLen::new(data.to_vec()).ok()? },
        [I2cPartOwned::Read { len, .. }] => I2cTransactionKindOwned::Read { len: *len },
        [I2cPartOwned::Write { data }, I2cPartOwned::Read { len, .. }] => {
            I2cTransactionKindOwned::WriteRead { write: MaxLen::new(data.to_vec()).ok()?, len: *len }
        }
        _ => return None,
    };
    Some(I2cTransactionOwned { name: MaxLen::default(), addr: call.addr, kind })
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_item_text::ItemText as _;
    use ww_i2c::I2cAddress;

    fn call(parts: Vec<I2cPartOwned>, outcome: I2cOutcomeOwned) -> I2cCallOwned {
        I2cCallOwned {
            start: Nanos::new(5),
            end: Nanos::new(9),
            addr: I2cAddress::seven(0x68).expect("7-bit"),
            parts: MaxLen::new(parts).expect("few parts"),
            outcome,
        }
    }

    fn write(data: &[u8]) -> I2cPartOwned {
        I2cPartOwned::Write { data: MaxLen::new(data.to_vec()).expect("short") }
    }

    fn read(len: u16, data: &[u8]) -> I2cPartOwned {
        I2cPartOwned::Read {
            len: Bytes::new(len),
            data: MaxLen::new(data.to_vec()).expect("short"),
        }
    }

    fn back(call: &I2cCallOwned) -> Option<I2cCallOwned> {
        call_of_line(&call.line(), call.start, call.end)
    }

    #[test]
    fn a_call_reads_back_from_its_line() {
        let nack = |byte| I2cOutcomeOwned::Nack { part: 0, byte };
        let late = I2cOutcomeOwned::Nack { part: 1, byte: Some(2) };
        for call in [
            call(vec![write(&[0x75]), read(1, &[0x71])], I2cOutcomeOwned::Done),
            call(vec![write(&[0x10, 0xAB])], I2cOutcomeOwned::Done),
            call(vec![write(&[])], nack(Some(0))),
            call(vec![read(300, &[])], nack(Some(0))),
            call(vec![read(2, &[])], nack(None)),
            call(vec![write(&[1]), write(&[2, 3])], late),
        ] {
            assert_eq!(back(&call), Some(call.clone()), "{}", call.line());
        }
    }

    #[test]
    fn a_line_that_leaves_something_out_is_no_call() {
        let error = MaxLen::new("no power".to_owned()).expect("short");
        let failed = call(vec![read(2, &[])], I2cOutcomeOwned::Failed { error });
        assert_eq!(back(&failed), None, "the error is not in the line");
        for line in ["", "0x68 71", "0x68 W ?", "0x68 W 1Z", "sound"] {
            assert_eq!(call_of_line(line, Nanos::new(0), Nanos::new(0)), None, "{line}");
        }
    }

    #[test]
    fn a_register_read_is_sent_again_and_a_longer_call_is_not() {
        let once = call(vec![write(&[0x75]), read(1, &[0x71])], I2cOutcomeOwned::Done);
        let kind = again(&once).expect("a write and a read").kind;
        let register = MaxLen::new(vec![0x75]).expect("short");
        assert_eq!(kind, I2cTransactionKindOwned::WriteRead { write: register, len: Bytes::new(1) });
        assert_eq!(again(&call(vec![write(&[1]), write(&[2])], I2cOutcomeOwned::Done)), None);
        assert_eq!(
            again(&call(vec![write(&[1; 65]), read(1, &[])], I2cOutcomeOwned::Done)),
            None,
            "too long for a list"
        );
    }
}

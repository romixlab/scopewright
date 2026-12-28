//! How long an answer may be.

use crate::Refusal;
use crate::rounding::rounded;
use serde_json::{Map, Value};

/// What a face puts around an answer, `{"Ok":..}`, in bytes.
const ENVELOPE_JSON_MAX: usize = 64;

/// Fewest bytes a caller may limit an answer to.
const BYTES_MIN: u64 = 500;

/// How long an answer may be: `whole` as the API gives it, `asked` with its numbers rounded, as its caller reads it.
pub(crate) struct Room {
    whole_len_max: usize,
    asked_len_max: Option<usize>,
}

/// An answer that is too long.
pub(crate) struct Over {
    len: usize,
    len_max: usize,
    refusal: Refusal,
}

impl Room {
    /// The room for the answer to `args`, whose `bytes` it takes out; an answer of the API has `reply_len_max` bytes at most.
    pub(crate) fn of(args: &mut Map<String, Value>, reply_len_max: usize) -> Result<Self, Refusal> {
        let whole_len_max = reply_len_max.saturating_sub(ENVELOPE_JSON_MAX);
        let asked_len_max = match args.remove("bytes") {
            None | Some(Value::Null) => None,
            Some(bytes) => {
                let bytes = bytes.as_u64().filter(|bytes| *bytes >= BYTES_MIN);
                let bytes = bytes.ok_or_else(|| Refusal::argument("bytes", format!("a whole number, at least {BYTES_MIN}")))?;
                let len = usize::try_from(bytes).unwrap_or(usize::MAX);
                Some(len.saturating_sub(ENVELOPE_JSON_MAX))
            }
        };
        Ok(Self { whole_len_max, asked_len_max })
    }

    /// `answer` as text where it fits.
    pub(crate) fn takes(&self, mut answer: Value) -> Result<String, Over> {
        let text = answer.to_string();
        if text.len() > self.whole_len_max {
            return Err(Over {
                len: text.len(),
                len_max: self.whole_len_max,
                refusal: Refusal::TooLong,
            });
        }
        if let Some(len_max) = self.asked_len_max {
            rounded(&mut answer);
            let len = answer.to_string().len();
            if len > len_max {
                let needed = len.saturating_add(ENVELOPE_JSON_MAX);
                return Err(Over { len, len_max, refusal: Refusal::OverBytes { needed } });
            }
        }
        Ok(text)
    }
}

impl Over {
    /// How many of its `rows` to try next, fewer than now; the refusal where there are none to leave out.
    pub(crate) fn fewer(self, rows: usize) -> Result<usize, Refusal> {
        if rows <= 1 {
            return Err(self.refusal);
        }
        // rows differ in length, so a tenth less than fit on average
        let fit = rows.saturating_mul(self.len_max) / self.len * 9 / 10;
        Ok(fit.clamp(1, rows - 1))
    }
}

#[cfg(test)]
mod tests {
    use super::Room;
    use serde_json::{Map, Value, json};

    fn args(bytes: Value) -> Map<String, Value> {
        Map::from_iter([("bytes".to_owned(), bytes)])
    }

    #[test]
    fn a_limit_counts_the_rounded_numbers() {
        let exact = json!(vec![0.123_456_789_012; 60]);
        let len = exact.to_string().len();
        let room = Room::of(&mut args(json!(700)), 10_000).expect("a limit");
        assert!(len > 700, "{len} bytes in full");
        assert_eq!(room.takes(exact.clone()).ok(), Some(exact.to_string()), "given in full");
        let room = Room::of(&mut args(json!(500)), 10_000).expect("a limit");
        let over = room.takes(exact).err().expect("too long");
        assert!((1..60).contains(&over.fewer(60).expect("fewer rows")));
    }

    #[test]
    fn a_limit_is_a_number_that_holds_an_answer() {
        for wrong in [json!(10), json!("1000"), json!(-1), json!(1000.5)] {
            assert!(Room::of(&mut args(wrong), 10_000).is_err());
        }
        let mut taken = args(json!(1000));
        assert!(Room::of(&mut taken, 10_000).is_ok());
        assert!(taken.is_empty(), "eventfull does not know the argument");
    }
}

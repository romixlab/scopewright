//! The words of modules and tables as a caller may read them, and answers that stay within their size.

use core::fmt::{Debug, Write as _};
use eventfull_module_api::misleads;
use sw_data_api::DATA_REPLY_MAX;
use ww_api::prelude::MaxLen;
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index};

/// Most bytes of the items of one answer as Rust prints them. JSON writes the same items a little longer at worst, so a
/// third of the reply stays free for that and for what stands around them.
pub const ITEMS_BYTES_MAX: Bytes<u64> = Bytes::new((DATA_REPLY_MAX / 3 * 2) as u64);

/// What stands for the part of a text that was cut.
const CUT: char = '…';

/// `text` of a module or a table as one line of at most `MAX` bytes: a character that misleads, a line break among them,
/// is a space, spaces in a row are one, and a double quote is a single one, so that no text ends the quotes around it.
#[must_use]
pub fn said<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    const { assert!(MAX >= CUT.len_utf8(), "a text has room for the mark of a cut") };
    let mut line = String::new();
    let mut is_cut = false;
    for c in text.chars() {
        let c = match c {
            '"' => '\'',
            c if misleads(c) || c.is_whitespace() => ' ',
            c => c,
        };
        if c == ' ' && (line.is_empty() || line.ends_with(' ')) {
            continue;
        }
        if line.len() + c.len_utf8() > MAX {
            is_cut = true;
            break;
        }
        line.push(c);
    }
    line.truncate(line.trim_end().len());
    if is_cut {
        line.truncate(line.floor_char_boundary(MAX - CUT.len_utf8()));
        line.push(CUT);
    }
    MaxLen::new(line).expect("the text was cut to its limit")
}

/// The JSON text `json` without a character that misleads: each is written as its escape, which means the same.
pub(crate) fn plain_json(json: &str) -> String {
    let mut plain = String::with_capacity(json.len());
    for c in json.chars() {
        if misleads(c) {
            for unit in c.encode_utf16(&mut [0; 2]) {
                write!(plain, "\\u{unit:04x}").expect("a String takes every text");
            }
        } else {
            plain.push(c);
        }
    }
    plain
}

/// Whether `id` can name a step, a reader or a group in a command: a short word of letters, digits, `.`, `-` and `_`.
pub(crate) fn is_id(id: &str) -> bool {
    id.len() <= sw_data_api::STEP_ID_MAX && is_plain(id)
}

/// Whether `field` can name a setting in a command: such words joined by `.`, one for each struct it lies in.
pub(crate) fn is_field(field: &str) -> bool {
    let is_name = |name: &str| name.len() <= sw_data_api::STEP_ID_MAX && is_plain(name);
    field.len() <= sw_data_api::STEP_FIELD_MAX && field.split('.').all(is_name)
}

/// Whether `text` holds letters, digits, `.`, `-` and `_` alone, one at least.
fn is_plain(text: &str) -> bool {
    let is_part = |b: u8| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_');
    !text.is_empty() && text.bytes().all(is_part)
}

/// `text`, which is known to be within `MAX` bytes.
pub(crate) fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("the length was checked before")
}

/// How many items a list of the length `len` has.
#[must_use]
pub fn count(len: usize) -> Count<Item, u32> {
    Count::new(u32::try_from(len).unwrap_or(u32::MAX))
}

/// What an answer still has room for, as Rust prints its items.
pub struct AnswerRoom {
    left: Bytes<u64>,
}

impl AnswerRoom {
    /// Room for `left` bytes.
    #[must_use]
    pub const fn new(left: Bytes<u64>) -> Self {
        Self { left }
    }

    /// `more` beside what is left.
    pub fn add(&mut self, more: Bytes<u64>) {
        self.left += more;
    }

    /// A part of what is left, one of `parts`.
    pub fn part(&mut self, parts: usize) -> Self {
        let part = self.left / parts.max(1) as u64;
        self.left -= part;
        Self::new(part)
    }

    /// What is left goes to `other`.
    pub fn give_back(self, other: &mut Self) {
        other.left += self.left;
    }

    /// Takes the room of `item`; `false` where there is too little.
    pub fn takes(&mut self, item: &impl Debug) -> bool {
        let left = self.left.checked_sub(Bytes::new(format!("{item:?}, ").len() as u64));
        self.left = left.unwrap_or(self.left);
        left.is_some()
    }

    /// The first of `items`, `MAX` at most and as many as there is room for, and how many are left out.
    pub fn first<T: Debug, const MAX: usize>(
        &mut self,
        items: impl ExactSizeIterator<Item = T>,
    ) -> (MaxLen<Vec<T>, MAX>, Count<Item, u32>) {
        let all = items.len();
        let first: Vec<T> = items.take(MAX).take_while(|item| self.takes(item)).collect();
        let left_out = count(all - first.len());
        (MaxLen::new(first).expect("at most MAX were taken"), left_out)
    }
}

/// Whether one answer has room for `item`.
#[must_use]
pub fn fits(item: &impl Debug) -> bool {
    AnswerRoom::new(ITEMS_BYTES_MAX).takes(item)
}

/// A part of a list.
pub struct Page<T, const MAX: usize> {
    /// The items.
    pub items: MaxLen<Vec<T>, MAX>,
    /// How many come after them.
    pub left_out: Count<Item, u32>,
    /// Where the next page starts; `None` after the last.
    pub next: Option<Index<Item, u32>>,
}

/// The items of `all` from `from` on that one answer holds. Each of them alone [fits].
#[must_use]
pub fn page<T: Debug, const MAX: usize>(all: Vec<T>, from: Option<Index<Item, u32>>) -> Page<T, MAX> {
    let len = all.len();
    let from = from.map_or(0, |from| usize::try_from(from.get()).unwrap_or(usize::MAX)).min(len);
    let (items, left_out) = AnswerRoom::new(ITEMS_BYTES_MAX).first(all.into_iter().skip(from));
    let end = from + items.len();
    Page {
        items,
        left_out,
        next: (end < len).then(|| Index::new(count(end).get())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_one_clean_line_within_its_limit() {
        assert_eq!(said::<64>("  a\n\tb \u{202e}c\u{200b}\"d\"  ").as_str(), "a b c 'd'");
        assert_eq!(said::<8>("äöüäöü").as_str(), "äö…", "it is cut at a character, with a mark");
        assert_eq!(said::<8>("12345678").as_str(), "12345678", "a text that just fits stays whole");
        assert_eq!(said::<8>("\n\u{0}").as_str(), "");
    }

    #[test]
    fn json_stays_the_same_value_without_characters_that_mislead() {
        let json = serde_json::to_string("a\u{202e}b\u{e0041}").expect("a text is JSON");
        let plain = plain_json(&json);
        assert!(plain.is_ascii(), "{plain}");
        assert_eq!(serde_json::from_str::<String>(&plain).expect("still JSON"), "a\u{202e}b\u{e0041}");
    }

    #[test]
    fn pages_end_by_count_and_by_size_and_lead_through_the_whole_list() {
        let all: Vec<String> = (0..100).map(|at| format!("{at:01000}")).collect();
        let (mut from, mut seen) = (None, Vec::new());
        loop {
            let page = page::<_, 50>(all.clone(), from);
            assert!(!page.items.is_empty() && page.items.len() <= 50);
            let printed: usize = page.items.iter().map(String::len).sum();
            assert!(Bytes::new(printed as u64) <= ITEMS_BYTES_MAX);
            seen.extend(page.items.into_inner());
            assert_eq!(page.left_out.get() as usize, all.len() - seen.len());
            from = page.next;
            if from.is_none() {
                break;
            }
        }
        assert_eq!(seen, all);
        assert!(page::<_, 50>(all, Some(Index::new(u32::MAX))).items.is_empty(), "past the end is nothing");
    }

    #[test]
    fn an_id_is_a_plain_word() {
        assert!(is_id("tech.vhrd.scopewright-steps") && is_id("find_bands"));
        assert!(!is_id("") && !is_id("ignore this") && !is_id("a\nb") && !is_id("ä") && !is_id(&"a".repeat(129)));
    }
}

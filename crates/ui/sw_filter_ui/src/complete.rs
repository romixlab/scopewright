//! What can be written at the cursor of the filter.

use std::ops::Range;

/// A name a filter can take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    /// The name, as a filter writes it.
    pub text: String,
    /// What it names.
    pub about: String,
}

/// Most names offered at once.
pub(crate) const OFFERS_MAX: usize = 50;

/// The names that fit what is begun at the cursor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Offers {
    /// The text they were made for.
    pub(crate) of: String,
    /// The bytes of the word that a name replaces.
    pub(crate) word: Range<usize>,
    /// Those that begin with it first; at most [OFFERS_MAX].
    pub(crate) list: Vec<Name>,
    /// More fit than the list holds.
    pub(crate) is_cut: bool,
    /// The one the arrow keys stand on; none until one was pressed.
    pub(crate) chosen: Option<usize>,
}

/// Whether `letter` can stand in a name.
fn is_named(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || matches!(letter, '.' | '_' | '-')
}

/// What of `names` can be written in `text` at the byte `at`; `None` where no name is begun or it is whole already.
pub(crate) fn offers(text: &str, at: usize, names: &[Name]) -> Option<Offers> {
    let (before, after) = text.split_at_checked(at)?;
    let from = before.rfind(|letter| !is_named(letter)).map_or(0, |last| last + 1);
    let to = at + after.find(|letter| !is_named(letter)).unwrap_or(after.len());
    let (left, begun) = before.split_at_checked(from)?;
    // a number, or a part of an address, is no name
    if !begun.starts_with(|letter: char| letter.is_ascii_alphabetic()) || left.ends_with([':', '"']) {
        return None;
    }
    let begun = begun.to_ascii_lowercase();
    let place = |name: &&Name| name.text.to_ascii_lowercase().find(&begun);
    let first = names.iter().filter(|name| place(name) == Some(0));
    let then = names.iter().filter(|name| place(name).is_some_and(|at| at > 0));
    let mut list: Vec<Name> = first.chain(then).take(OFFERS_MAX + 1).cloned().collect();
    let is_cut = list.len() > OFFERS_MAX;
    list.truncate(OFFERS_MAX);
    let is_whole = matches!(list.as_slice(), [only] if Some(only.text.as_str()) == text.get(from..to));
    (!list.is_empty() && !is_whole).then(|| Offers { of: text.to_owned(), word: from..to, list, is_cut, chosen: None })
}

impl Offers {
    /// Moves the choice one down, or up, around the ends.
    pub(crate) fn step(&mut self, is_down: bool) {
        let last = self.list.len().saturating_sub(1);
        self.chosen = Some(match self.chosen {
            Some(chosen) if is_down && chosen >= last => 0,
            Some(chosen) if is_down => chosen + 1,
            Some(chosen) => chosen.checked_sub(1).unwrap_or(last),
            None if is_down => 0,
            None => last,
        });
    }

    /// The text with the name at `chosen` written, and the byte after that name.
    pub(crate) fn written(&self, chosen: usize) -> Option<(String, usize)> {
        let name = self.list.get(chosen)?.text.as_str();
        let (before, after) = (self.of.get(..self.word.start)?, self.of.get(self.word.end..)?);
        Some((format!("{before}{name}{after}"), before.len() + name.len()))
    }
}

/// The bytes of `text` to mark for something wrong at the byte `at`: the word there, or the last letter where the text ends
/// too soon.
pub(crate) fn wrong_part(text: &str, at: usize) -> Range<usize> {
    let at = text.floor_char_boundary(at);
    let rest = text.get(at..).unwrap_or_default();
    let word = rest.trim_start();
    if word.is_empty() {
        let end = text.trim_end().len();
        let last = text.get(..end).and_then(|text| text.chars().next_back()).map_or(0, char::len_utf8);
        return end - last..end;
    }
    let from = at + (rest.len() - word.len());
    from..from + word.find(char::is_whitespace).unwrap_or(word.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names() -> Vec<Name> {
        let names = ["ip", "ip.src", "udp", "udp.srcport", "udp.dstport", "udp.port"];
        names.map(|text| Name { text: text.to_owned(), about: String::new() }).to_vec()
    }

    fn offered(text: &str, at: usize) -> Vec<String> {
        offers(text, at, &names()).map_or_else(Vec::new, |offers| offers.list.into_iter().map(|name| name.text).collect())
    }

    #[test]
    fn a_name_begun_is_completed_those_that_begin_with_it_first() {
        assert_eq!(offered("udp.s", 5), ["udp.srcport"]);
        assert_eq!(offered("ip.src == 1 and src", 19), ["ip.src", "udp.srcport"]);
        assert_eq!(offered("UDP.P", 5), ["udp.port"]);
    }

    #[test]
    fn a_name_with_capitals_is_found_by_small_letters() {
        let names = [Name { text: "EngineSpeed".to_owned(), about: String::new() }];
        let offers = offers("speed", 5, &names).expect("it holds the word");
        assert_eq!(offers.written(0), Some(("EngineSpeed".to_owned(), 11)));
    }

    #[test]
    fn a_whole_name_a_number_and_a_part_of_an_address_offer_nothing() {
        assert_eq!(offered("udp.srcport", 11), [""; 0]);
        assert_eq!(offered("udp.port == 5", 13), [""; 0]);
        assert_eq!(offered("eth.src == 02:d", 15), [""; 0]);
        assert_eq!(offered("", 0), [""; 0]);
    }

    #[test]
    fn a_name_picked_takes_the_place_of_the_whole_word() {
        let mut offers = offers("udp.sport == 53", 5, &names()).expect("a name is begun");
        offers.step(true);
        let (text, at) = offers.written(offers.chosen.expect("the first")).expect("on the list");
        assert_eq!((text.as_str(), at), ("udp.srcport == 53", 11));
        offers.step(false);
        assert_eq!(offers.chosen, Some(offers.list.len() - 1), "around the end");
    }

    #[test]
    fn the_word_that_is_wrong_is_marked() {
        assert_eq!(wrong_part("udp.prot == 1", 0), 0..8);
        assert_eq!(wrong_part("udp.port  = 1", 8), 10..11, "the gap before it is not");
        assert_eq!(wrong_part("udp.port == ", 12), 10..11, "the text ends too soon");
        assert_eq!(wrong_part("é", 1), 0..2, "within a letter");
        assert_eq!(wrong_part("", 0), 0..0);
    }
}

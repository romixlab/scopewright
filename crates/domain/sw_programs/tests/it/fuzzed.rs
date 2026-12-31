//! What holds for any text given to the reader of withdrawn programs: the fuzz target `withdrawn_modules` and the replay of its
//! corpus both call [check].

use sw_programs::WithdrawnList;

/// Reads `bytes` as a list; its number, where it is one. There is one text for one list, so nothing that differs from it by a
/// byte reads as the same list.
///
/// # Panics
///
/// Where a list that reads is written as another text.
pub fn check(bytes: &[u8]) -> Option<String> {
    let text = core::str::from_utf8(bytes).ok()?;
    let list = WithdrawnList::parse(text).ok()?;
    assert_eq!(list.to_text(), text, "one text for one list");
    Some(list.number().to_string())
}

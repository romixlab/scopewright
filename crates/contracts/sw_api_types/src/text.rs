//! Text of a device, a file or an agent that a person or another program reads.

/// Whether `c` is not seen, or changes how what stands around it reads: a mark or an override of the direction, a
/// character of no width, a line separator, a tag, a variation of the character before it.
///
/// They are the characters Unicode calls default ignorable, and those that format a line.
pub fn is_hidden(c: char) -> bool {
    matches!(
        c,
        '\u{ad}'
            | '\u{34f}'
            | '\u{61c}'
            | '\u{115f}'..='\u{1160}'
            | '\u{17b4}'..='\u{17b5}'
            | '\u{180b}'..='\u{180f}'
            | '\u{200b}'..='\u{200f}'
            | '\u{2028}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{3164}'
            | '\u{fe00}'..='\u{fe0f}'
            | '\u{feff}'
            | '\u{ffa0}'
            | '\u{fff0}'..='\u{fffb}'
            | '\u{1bca0}'..='\u{1bca3}'
            | '\u{1d173}'..='\u{1d17a}'
            | '\u{e0000}'..='\u{e0fff}'
    )
}

#[cfg(test)]
mod tests {
    use super::is_hidden;

    #[test]
    fn marks_of_direction_and_characters_of_no_width_are_hidden() {
        let direction = "\u{61c}\u{200e}\u{200f}\u{202a}\u{202b}\u{202c}\u{202d}\u{202e}\u{2066}\u{2067}\u{2068}\u{2069}";
        let no_width = "\u{200b}\u{200c}\u{200d}\u{2060}\u{feff}\u{180e}";
        let tags = "\u{e0000}\u{e0001}\u{e0041}\u{e007f}\u{fe0f}\u{e0100}\u{e01ef}";
        for c in direction.chars().chain(no_width.chars()).chain(tags.chars()) {
            assert!(is_hidden(c), "{}", c.escape_unicode());
        }
    }

    #[test]
    fn letters_signs_and_spaces_are_seen() {
        assert!(!"aZ 0{}\u{e9}\u{3a9}\u{5d0}\u{9ad8}\u{1f600}".chars().any(is_hidden));
    }
}

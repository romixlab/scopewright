//! The sentences that the reader of sound files says of what a file lacks, in the few words a job's phase has room for.

use crate::head::joined;

/// What a sentence holds, any one of these, and the same in a few words that go on "read, but".
pub type FewWords = (&'static [&'static str], &'static str);

/// The words of sound files, the gravest first.
const WORDS: [FewWords; 7] = [
    (
        &[
            "are damaged or no sound",
            "Sound is damaged or missing at",
            "The sound is damaged in places",
        ],
        "damaged parts are left out",
    ),
    (&["ends before its sound does"], "its end may be missing"),
    (&["The file holds more sounds"], "it holds more sounds"),
    (&["The picture of the film is left out"], "its picture is left out"),
    (&["how much silence its encoder added"], "an encoder's silence may surround it"),
    (&["more samples than it states"], "samples past its stated end are left out"),
    (&["of its tags are left out"], "some of its tags are left out"),
];

/// What `sentences` say in all, in a few words that go on "read, but": at most 54 bytes, so the gravest things only. None
/// where they say nothing of the sound that is there.
pub fn in_few_words(sentences: &[&str]) -> Option<String> {
    in_words_of(&WORDS, sentences)
}

/// [in_few_words] for a file of another kind, with its own `words`, the gravest first.
pub fn in_words_of(words: &[FewWords], sentences: &[&str]) -> Option<String> {
    let is_said = |marks: &[&str]| sentences.iter().any(|sentence| marks.iter().any(|mark| sentence.contains(mark)));
    joined(words.iter().filter_map(|(marks, words)| is_said(marks).then_some(*words)))
}

#[cfg(test)]
mod tests {
    use super::in_few_words;

    #[test]
    fn sentences_are_told_in_few_words_the_gravest_first() {
        assert_eq!(in_few_words(&[]), None);
        assert_eq!(in_few_words(&["The file has no date."]), None);
        let said = [
            "The picture of the film is left out.",
            "The file holds more sounds. Only the first is read.",
        ];
        assert_eq!(in_few_words(&said).as_deref(), Some("it holds more sounds and its picture is left out"));
        let grave = [
            said[0],
            "12 bytes of the file are damaged or no sound, and are left out.",
            "It ends before its sound does.",
        ];
        assert_eq!(in_few_words(&grave).as_deref(), Some("damaged parts are left out and its end may be missing"));
    }
}

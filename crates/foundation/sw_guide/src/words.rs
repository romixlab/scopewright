//! Words as the search compares them: in lower case, without the endings of English, the empty ones left out.

/// Words that say nothing of a job.
const EMPTY: &[&str] = &[
    "a",
    "all",
    "also",
    "an",
    "and",
    "any",
    "app",
    "are",
    "as",
    "at",
    "be",
    "by",
    "do",
    "does",
    "each",
    "for",
    "from",
    "get",
    "give",
    "has",
    "have",
    "how",
    "i",
    "if",
    "in",
    "into",
    "is",
    "it",
    "its",
    "like",
    "me",
    "my",
    "need",
    "no",
    "not",
    "of",
    "on",
    "one",
    "or",
    "please",
    "scopewright",
    "should",
    "some",
    "that",
    "the",
    "their",
    "them",
    "then",
    "there",
    "these",
    "they",
    "this",
    "to",
    "use",
    "want",
    "was",
    "we",
    "what",
    "when",
    "where",
    "which",
    "will",
    "with",
    "would",
    "you",
    "your",
];

/// Words that follow the verb `can`, and never the bus.
const AFTER_THE_VERB: &[&str] = &[
    "a",
    "agents",
    "be",
    "i",
    "it",
    "one",
    "scopewright",
    "the",
    "they",
    "this",
    "we",
    "you",
];

/// Fewest characters that stay when a verb's ending goes.
const STEM_MIN: usize = 3;

/// How a text means `can`: the bus or the verb.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Can {
    /// Always the bus: a command's path, a name.
    Bus,
    /// The bus in capitals only: a sentence of the app's own.
    Verb,
    /// What the words around it say: a question.
    Asked,
}

/// A word of a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Word {
    /// As it was written, in lower case.
    pub(crate) written: String,
    /// As the search compares it.
    pub(crate) stem: String,
}

/// The words of `text` that say something, each stem once, in their order.
pub(crate) fn words(text: &str, can: Can) -> Vec<Word> {
    let all: Vec<&str> = text.split(|letter: char| !letter.is_alphanumeric()).filter(|word| !word.is_empty()).collect();
    let mut out: Vec<Word> = Vec::new();
    let after = all.iter().skip(1).copied().map(Some).chain([None]);
    for (word, next) in all.iter().zip(after) {
        if is_the_verb(word, next, can) {
            continue;
        }
        let written = word.to_lowercase();
        let stem = stem(&written);
        let is_new = out.iter().all(|known| known.stem != stem);
        if is_new && !EMPTY.contains(&written.as_str()) {
            out.push(Word { written, stem });
        }
    }
    out
}

/// Whether `word`, with the word `next` behind it, is the verb `can`.
fn is_the_verb(word: &str, next: Option<&str>, can: Can) -> bool {
    if word == "CAN" || !word.eq_ignore_ascii_case("can") {
        return false;
    }
    match can {
        Can::Bus => false,
        Can::Verb => true,
        Can::Asked => next.is_some_and(|next| AFTER_THE_VERB.iter().any(|known| next.eq_ignore_ascii_case(known))),
    }
}

/// `word`, in lower case, without its endings: `filters`, `filtered` and `filter` give the same.
fn stem(word: &str) -> String {
    let word = singular(word);
    let word = ["ing", "ed", "ment"].into_iter().find_map(|ending| without(word, ending)).unwrap_or(word);
    let word = without(word, "er").unwrap_or(word);
    let word = without(word, "e").unwrap_or(word);
    word.strip_suffix('y').map_or_else(|| word.to_owned(), |rest| format!("{rest}i"))
}

/// `word` without the `s` of its plural; `bus`, `loss` and `axis` have none.
fn singular(word: &str) -> &str {
    if word.ends_with("sis") {
        return word.strip_suffix("is").unwrap_or(word);
    }
    if ["ss", "us", "is"].iter().any(|ending| word.ends_with(ending)) {
        return word;
    }
    word.strip_suffix('s').filter(|rest| rest.chars().count() > 1).unwrap_or(word)
}

/// `word` without `ending` and without the letter it doubled (`running`), where a stem is left.
fn without<'a>(word: &'a str, ending: &str) -> Option<&'a str> {
    let rest = word.strip_suffix(ending).filter(|rest| rest.chars().count() >= STEM_MIN)?;
    let mut back = rest.chars().rev();
    let (last, before) = (back.next()?, back.next()?);
    let is_doubled = last == before && last.is_ascii_alphabetic() && !matches!(last, 'e' | 'l' | 'o' | 's' | 'z');
    Some(if is_doubled {
        rest.strip_suffix(last).unwrap_or(rest)
    } else {
        rest
    })
}

#[cfg(test)]
mod tests {
    use super::{Can, stem, words};

    fn stems(text: &str, can: Can) -> Vec<String> {
        words(text, can).into_iter().map(|word| word.stem).collect()
    }

    #[test]
    fn the_forms_of_a_word_are_one() {
        for forms in [
            ["filter", "filters", "filtered", "filtering"].as_slice(),
            &["record", "records", "recorded", "recorder"],
            &["analysis", "analyses", "analyse", "analysing"],
            &["bus", "buses"],
            &["run", "running", "runs"],
            &["scroll", "scrolling"],
            &["query", "queries"],
            &["identify", "identified", "identifier", "identifiers"],
            &["measure", "measuring", "measurement"],
            &["frame", "frames"],
        ] {
            let all: Vec<String> = forms.iter().map(|word| stem(word)).collect();
            assert!(all.iter().all(|stem| *stem == all[0]), "{forms:?} give {all:?}");
        }
    }

    #[test]
    fn words_that_differ_stay_apart() {
        for [one, other] in [
            ["record", "recover"],
            ["compare", "compute"],
            ["string", "strip"],
            ["time", "timeline"],
            ["port", "portwright"],
        ] {
            assert_ne!(stem(one), stem(other));
        }
    }

    #[test]
    fn the_verb_can_is_not_the_bus() {
        assert_eq!(stems("filter a can bus", Can::Asked), ["filt", "can", "bus"]);
        assert_eq!(stems("Can it filter?", Can::Asked), ["filt"]);
        assert_eq!(stems("what can be filtered", Can::Asked), ["filt"]);
        assert_eq!(stems("CAN it filter", Can::Asked), ["can", "filt"]);
        assert_eq!(stems("a script can send", Can::Verb), ["script", "send"]);
        assert_eq!(stems("session.can.send", Can::Bus), ["session", "can", "send"]);
    }

    #[test]
    fn empty_and_repeated_words_are_left_out() {
        assert_eq!(stems("the frames of a frame", Can::Verb), ["fram"]);
        assert!(stems("  ?! ", Can::Asked).is_empty());
    }
}

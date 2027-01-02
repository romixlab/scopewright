//! The labels of a transfer where its whole line does not fit (SPI-1): the words of both sides cut to fewer and fewer, so
//! that a lane shows as many bytes as it has room for.

use sw_describe::starts;

/// The words of a side that a label without the other side shows at most: about as wide as one word of each.
const ALONE_MAX: usize = 3;

/// The words of each of `sides`, a name and its words in hex each, cut to fewer and fewer: `out 9F 00…, in FF EF…`, then the
/// first side alone, `out 9F 00…`. A side nobody watched has no words, and is left out.
pub(crate) fn shortened(sides: &[(&str, Vec<String>)]) -> Vec<String> {
    let watched: Vec<_> = sides.iter().filter(|(_, words)| !words.is_empty()).collect();
    let Some(longest) = watched.iter().map(|(_, words)| words.as_slice()).max_by_key(|words| words.len()) else {
        return Vec::new();
    };
    let side = |(name, words): &(&str, Vec<String>), kept: usize| match words.get(..kept).filter(|kept| kept.len() < words.len()) {
        Some(kept) => format!("{name} {}…", kept.join(" ")),
        None => format!("{name} {}", words.join(" ")),
    };
    let both = |kept: &[String]| watched.iter().map(|one| side(one, kept.len())).collect::<Vec<_>>().join(", ");
    let mut labels: Vec<String> = starts(longest).map(both).collect();
    if let [(name, words), _] = watched.as_slice() {
        let kept = words.get(..ALONE_MAX).unwrap_or(words);
        let fewer = std::iter::once(kept).chain(starts(kept));
        labels.extend(fewer.map(|kept| format!("{name} {}…", kept.join(" "))));
    }
    labels
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(of: &str) -> Vec<String> {
        of.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn both_sides_lose_their_last_words_then_the_second_goes() {
        let cut = shortened(&[("out", words("9F 00 00 00")), ("in", words("FF EF 40 18"))]);
        let expected = [
            "out 9F 00 00…, in FF EF 40…",
            "out 9F 00…, in FF EF…",
            "out 9F…, in FF…",
            "out 9F 00 00…",
            "out 9F 00…",
            "out 9F…",
        ];
        assert_eq!(cut, expected);
    }

    #[test]
    fn a_side_nobody_watched_takes_no_room() {
        let cut = shortened(&[("out", Vec::new()), ("in", words("FF EF 40"))]);
        assert_eq!(cut, ["in FF EF…", "in FF…"]);
        assert!(shortened(&[("out", Vec::new()), ("in", Vec::new())]).is_empty());
    }

    #[test]
    fn a_shorter_side_stays_whole_as_long_as_it_can() {
        let cut = shortened(&[("out", words("9F")), ("in", words("FF EF 40"))]);
        assert_eq!(cut[..2], ["out 9F, in FF EF…", "out 9F, in FF…"]);
    }
}

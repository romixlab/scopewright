//! The texts of scripts that an agent on another PC wrote any of (AI-32), each with that agent. A run of one asks for each
//! file as the agent does. The app keeps them apart from every project, as a project may go to other people.

use crate::known::TextHash;
use std::collections::VecDeque;
use sw_actors::FarText;

/// Most texts remembered; the oldest goes first.
pub const FAR_MAX: usize = 8192;

/// The texts, each by its hash.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FarTexts {
    texts: VecDeque<(TextHash, FarText)>,
    /// The list could not be read whole, so any text it does not name may be one.
    is_unread: bool,
}

impl FarTexts {
    /// A list that could not be read: every text counts as one of an agent that is not known.
    #[must_use]
    pub fn unread() -> Self {
        Self { is_unread: true, ..Self::default() }
    }

    /// Whether it was not read whole.
    #[must_use]
    pub fn is_unread(&self) -> bool {
        self.is_unread
    }

    /// Who wrote any of the text of `hash`.
    #[must_use]
    pub fn of(&self, hash: TextHash) -> FarText {
        let named = self.texts.iter().find(|(text, _)| *text == hash).map(|(_, far)| far.clone());
        let unnamed = if self.is_unread { FarText::Unknown } else { FarText::Absent };
        named.unwrap_or(unnamed)
    }

    /// Notes that `far` wrote any of the text of `hash`, besides who is noted for it.
    pub fn add(&mut self, hash: TextHash, far: FarText) {
        if !far.is_far() {
            return;
        }
        let had = self.texts.iter().position(|(text, _)| *text == hash).and_then(|at| self.texts.remove(at));
        let far = had.map_or(FarText::Absent, |(_, had)| had).with(far);
        while self.texts.len() >= FAR_MAX {
            self.texts.pop_front();
        }
        self.texts.push_back((hash, far));
    }

    /// Adds all that `read`, a list from the disk, holds.
    pub fn join(&mut self, read: Self) {
        self.is_unread |= read.is_unread;
        read.texts.into_iter().for_each(|(hash, far)| self.add(hash, far));
    }

    /// Reads what [Self::to_text] wrote. A line that is not understood makes the list one that was not read whole.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut texts = Self::default();
        for line in text.lines() {
            match read(line) {
                Some((hash, far)) => texts.add(hash, far),
                None => texts.is_unread = true,
            }
        }
        texts
    }

    /// One line per text, the oldest first: 64 hex digits, then the PC and the program of the agent, where it is one.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        for (hash, far) in &self.texts {
            text.push_str(&hash.to_hex());
            if let FarText::Of { program, pc } = far
                && is_plain(program)
                && is_plain(pc)
            {
                [pc, program].into_iter().for_each(|name| {
                    text.push('\t');
                    text.push_str(name);
                });
            }
            text.push('\n');
        }
        text
    }
}

/// Whether `name` can stand in a line.
fn is_plain(name: &str) -> bool {
    !name.is_empty() && !name.chars().any(char::is_control)
}

/// The text of a line, and who wrote any of it; `None` for a line that is none.
fn read(line: &str) -> Option<(TextHash, FarText)> {
    let mut parts = line.split('\t');
    let hash = TextHash::from_hex(parts.next()?)?;
    let far = match (parts.next(), parts.next(), parts.next()) {
        (None, ..) => FarText::Unknown,
        (Some(pc), Some(program), None) if is_plain(pc) && is_plain(program) => {
            FarText::Of { program: program.to_owned(), pc: pc.to_owned() }
        }
        _ => return None,
    };
    Some((hash, far))
}

#[cfg(test)]
mod tests {
    use super::{FAR_MAX, FarTexts};
    use crate::known::TextHash;
    use sw_actors::FarText;

    fn claude(pc: &str) -> FarText {
        FarText::Of { program: "Claude".to_owned(), pc: pc.to_owned() }
    }

    #[test]
    fn who_wrote_a_text_survives_the_file() {
        let mut texts = FarTexts::default();
        let [one, both, odd] = ["one", "both", "odd"].map(TextHash::of);
        texts.add(one, claude("ann@build"));
        texts.add(both, claude("ann@build"));
        texts.add(both, claude("ann@lab"));
        texts.add(odd, claude("a\nb"));
        texts.add(TextHash::of("own"), FarText::Absent);
        let read = FarTexts::parse(&texts.to_text());
        assert_eq!(read.of(one), claude("ann@build"));
        assert_eq!([read.of(both), read.of(odd)], [FarText::Unknown, FarText::Unknown]);
        assert_eq!(read.of(TextHash::of("own")), FarText::Absent);
        assert!(!read.is_unread());
    }

    #[test]
    fn a_damaged_list_makes_every_text_one_that_asks() {
        let mut texts = FarTexts::default();
        texts.add(TextHash::of("one"), claude("ann@build"));
        for line in ["x".to_owned(), "\t".to_owned(), texts.to_text().trim_end().to_owned() + "\tmore"] {
            let read = FarTexts::parse(&format!("{}{line}\n", texts.to_text()));
            assert!(read.is_unread(), "{line}");
            assert_eq!(read.of(TextHash::of("other")), FarText::Unknown);
            assert_eq!(read.of(TextHash::of("one")), claude("ann@build"));
        }
        let mut joined = texts.clone();
        joined.join(FarTexts::unread());
        assert!(joined.is_unread());
    }

    #[test]
    fn the_oldest_goes_first() {
        let mut texts = FarTexts::default();
        (0..=FAR_MAX).for_each(|number| texts.add(TextHash::of(&number.to_string()), FarText::Unknown));
        assert_eq!(texts.of(TextHash::of("0")), FarText::Absent);
        assert_eq!(texts.of(TextHash::of("1")), FarText::Unknown);
    }
}

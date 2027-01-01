//! The texts of scripts that an agent on another PC wrote any of (AI-32), each with that agent. A run of one asks for each
//! file as the agent does. The app keeps them apart from every project, as a project may go to other people.

use crate::known::TextHash;
use std::collections::BTreeMap;
use sw_actors::FarText;
use ww_si::Count;
use ww_si::units::Item;

/// Most texts remembered. Each revision is one, as an older one may lie in a copy of the project or in the library.
pub const FAR_MAX: usize = 32_768;
/// The line that says that a text found no room.
const FULL: &str = "full";

/// The texts, each by its hash.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FarTexts {
    texts: BTreeMap<TextHash, FarText>,
    /// The list could not be read whole, so any text it does not name may be one.
    is_unread: bool,
    /// A text found no room, so any text the list does not name may be that one.
    is_full: bool,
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

    /// Whether a text found no room.
    #[must_use]
    pub fn is_full(&self) -> bool {
        self.is_full
    }

    /// How many texts it names, at most [FAR_MAX].
    #[must_use]
    pub fn count(&self) -> Count<Item, u32> {
        Count::new(u32::try_from(self.texts.len()).unwrap_or(u32::MAX))
    }

    /// Whether it holds nothing: no text, and none that found no room.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Who wrote any of the text of `hash`. Not known for a text that is not named once one found no room.
    #[must_use]
    pub fn of(&self, hash: TextHash) -> FarText {
        let unnamed = if self.is_unread || self.is_full {
            FarText::Unknown
        } else {
            FarText::Absent
        };
        self.texts.get(&hash).cloned().unwrap_or(unnamed)
    }

    /// Notes that `far` wrote any of the text of `hash`, besides who is noted for it. A full list takes no other text, and
    /// from then on each it does not name counts as one of an agent that is not known.
    pub fn add(&mut self, hash: TextHash, far: FarText) {
        if !far.is_far() {
            return;
        }
        if let Some(had) = self.texts.get_mut(&hash) {
            *had = core::mem::take(had).with(far);
        } else if self.texts.len() < FAR_MAX {
            self.texts.insert(hash, far);
        } else {
            self.is_full = true;
        }
    }

    /// Takes out what `kept`, which lies on the disk by now, says too.
    pub fn forget(&mut self, kept: &Self) {
        self.texts.retain(|hash, far| kept.texts.get(hash) != Some(far));
        self.is_full &= !kept.is_full;
    }

    /// Adds all that `read`, a list from the disk, holds.
    pub fn join(&mut self, read: Self) {
        self.is_unread |= read.is_unread;
        self.is_full |= read.is_full;
        read.texts.into_iter().for_each(|(hash, far)| self.add(hash, far));
    }

    /// Reads what [Self::to_text] wrote. A line that is not understood makes the list one that was not read whole.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut texts = Self::default();
        for line in text.lines() {
            if line == FULL {
                texts.is_full = true;
                continue;
            }
            match read(line) {
                Some((hash, far)) => texts.add(hash, far),
                None => texts.is_unread = true,
            }
        }
        texts
    }

    /// One line per text: 64 hex digits, then the PC and the program of the agent, where it is one. A last line `full` once
    /// a text found no room.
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
        if self.is_full {
            text.push_str(FULL);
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
    fn a_full_list_makes_every_text_it_does_not_name_one_that_asks() {
        let numbered = |number: usize| TextHash::of(&number.to_string());
        let mut texts = FarTexts::default();
        (0..FAR_MAX).for_each(|number| texts.add(numbered(number), claude("ann@build")));
        assert_eq!(texts.of(TextHash::of("own")), FarText::Absent, "each found room");
        texts.add(numbered(0), claude("ann@build"));
        assert_eq!(texts.of(TextHash::of("own")), FarText::Absent, "one it names takes no room");
        assert!(!texts.is_full());
        texts.add(numbered(FAR_MAX), claude("ann@build"));
        assert!(texts.is_full());
        assert_eq!(texts.count().get(), 32_768);
        let mut joined = FarTexts::default();
        joined.join(texts.clone());
        for full in [&texts, &FarTexts::parse(&texts.to_text()), &joined] {
            assert_eq!(full.of(numbered(0)), claude("ann@build"), "the first is still named");
            assert_eq!([full.of(numbered(FAR_MAX)), full.of(TextHash::of("own"))], [FarText::Unknown, FarText::Unknown]);
            assert!(!full.is_unread(), "it goes on being written");
        }
    }

    #[test]
    fn what_lies_on_the_disk_is_forgotten_alone() {
        let [one, two] = ["one", "two"].map(TextHash::of);
        let mut unsaved = FarTexts::default();
        unsaved.add(one, claude("ann@build"));
        unsaved.add(two, claude("ann@build"));
        let kept = unsaved.clone();
        unsaved.add(two, claude("ann@lab"));
        unsaved.forget(&kept);
        assert_eq!([unsaved.of(one), unsaved.of(two)], [FarText::Absent, FarText::Unknown]);
        assert!(!unsaved.is_empty());
        unsaved.forget(&unsaved.clone());
        assert!(unsaved.is_empty());
    }
}

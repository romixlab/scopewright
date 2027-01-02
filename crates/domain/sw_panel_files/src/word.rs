//! The words of `ww_panel` for a part that is added in the window: what each is, and how it is written at first.

use ww_panel::{Count, GridColumn, KindOwned, Points, UseIndex};

/// A part that the window can add to a panel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Word {
    /// Parts under a title.
    Section,
    /// Pages, one in front.
    Tabs,
    /// Parts beside each other.
    Row,
    /// Parts in columns and rows.
    Grid,
    /// Parts at any place.
    Free,
    /// A text that stays.
    Text,
    /// A value that is read.
    Reading,
    /// The course of a number.
    Chart,
    /// A number as a bar.
    Progress,
    /// A value as a state.
    Status,
    /// The values of a stream as a list.
    Table,
    /// A number or a text that is typed.
    Field,
    /// A number that is dragged.
    Slider,
    /// On or off.
    Switch,
    /// One of several values.
    Choice,
    /// A call without arguments.
    Button,
}

impl Word {
    /// The parts that show nothing of a device, in the order of the list.
    pub const PLAIN: [Self; 6] = [Self::Section, Self::Tabs, Self::Row, Self::Grid, Self::Free, Self::Text];

    /// The parts that show or set an item of a device. The first one that fits an item is the one it gets at a click.
    pub const OF_ITEMS: [Self; 10] = [
        Self::Button,
        Self::Switch,
        Self::Choice,
        Self::Field,
        Self::Slider,
        Self::Reading,
        Self::Chart,
        Self::Progress,
        Self::Status,
        Self::Table,
    ];

    /// Each word as the text has it, as a person calls it, and what it does.
    const TOLD: [(Self, &'static str, &'static str, &'static str); 16] = [
        (Self::Section, "section", "a section", "A group of parts under a title"),
        (Self::Tabs, "tabs", "pages", "Pages, with one of them in front: each part in it is a page"),
        (Self::Row, "row", "a row", "Parts beside each other, in the order of the text"),
        (Self::Grid, "grid", "a grid", "Columns and rows: a part is dragged to its cells"),
        (Self::Free, "free", "a free area", "An area in which a part is dragged to any place"),
        (Self::Text, "text", "a text", "A text that stays; its words are written in the file"),
        (Self::Reading, "reading", "a reading", "Shows the value"),
        (Self::Chart, "chart", "a chart", "Draws the course of the value over the last seconds"),
        (Self::Progress, "progress", "a progress bar", "Shows a share as a bar from 0 to 100 %"),
        (Self::Status, "status", "a status", "Shows the value as a state"),
        (Self::Table, "table", "a table", "Lists the values as they come"),
        (Self::Field, "field", "a field", "Sets the value that is typed"),
        (
            Self::Slider,
            "slider",
            "a slider",
            "Sets the value that is dragged. It needs min and max, which are written in the file; until then it is typed",
        ),
        (Self::Switch, "switch", "a switch", "Switches it on and off"),
        (Self::Choice, "choice", "a choice", "Sets one of its values"),
        (Self::Button, "button", "a button", "Calls it"),
    ];

    /// The word of the text.
    pub fn text(self) -> &'static str {
        self.told().0
    }

    /// What a person calls it, with its article: `a free area`, `pages`.
    pub fn named(self) -> &'static str {
        self.told().1
    }

    /// The same without the article, for a small button: `free area`.
    pub fn noun(self) -> &'static str {
        let named = self.named();
        named.strip_prefix("a ").unwrap_or(named)
    }

    /// What it does, as a sentence.
    pub fn about(self) -> &'static str {
        self.told().2
    }

    fn told(self) -> (&'static str, &'static str, &'static str) {
        let found = Self::TOLD.iter().find(|(word, ..)| *word == self);
        let (_, text, named, about) = found.expect("the table has every word: a test walks them");
        (text, named, about)
    }

    /// Whether other parts stand in it.
    pub(crate) const fn is_container(self) -> bool {
        matches!(self, Self::Section | Self::Tabs | Self::Row | Self::Grid | Self::Free)
    }

    /// The part as it is first bound to the entry `of`; `None` for one that shows nothing of a device.
    pub(crate) fn kind(self, of: UseIndex) -> Option<KindOwned> {
        self.shows(of).or_else(|| self.sets(of))
    }

    fn shows(self, of: UseIndex) -> Option<KindOwned> {
        Some(match self {
            Self::Reading => KindOwned::Reading { of, digits: None, warn_above: None, warn_below: None },
            Self::Chart => KindOwned::Chart { of, span: None },
            Self::Progress => KindOwned::Progress { of, min: None, max: None },
            Self::Status => KindOwned::Status { of },
            Self::Table => KindOwned::Table { of },
            _ => return None,
        })
    }

    fn sets(self, to: UseIndex) -> Option<KindOwned> {
        Some(match self {
            Self::Field => KindOwned::Field { to, min: None, max: None, step: None },
            Self::Slider => KindOwned::Slider { to, min: None, max: None, step: None },
            Self::Switch => KindOwned::Switch { to },
            Self::Choice => KindOwned::Choice { to, options: Vec::new() },
            Self::Button => KindOwned::Button { does: to },
            _ => return None,
        })
    }
}

/// How many columns a grid gets that is added in the window.
pub(crate) const COLUMNS: Count<GridColumn, u8> = Count::new(12);

/// The sides of a free area that is added in the window.
pub(crate) const AREA: [Points; 2] = [Count::new(640), Count::new(320)];

#[cfg(test)]
mod tests {
    use super::Word;
    use ww_panel::UseIndex;

    #[test]
    fn every_word_is_told_and_only_those_of_items_are_bound() {
        for word in Word::PLAIN.into_iter().chain(Word::OF_ITEMS) {
            assert!(!word.text().is_empty() && !word.about().is_empty(), "{word:?}");
        }
        assert_eq!((Word::Free.named(), Word::Free.noun()), ("a free area", "free area"));
        assert_eq!((Word::Tabs.named(), Word::Tabs.noun()), ("pages", "pages"));
        assert!(Word::PLAIN.iter().all(|word| word.kind(UseIndex::new(0)).is_none()));
        assert!(Word::OF_ITEMS.iter().all(|word| word.kind(UseIndex::new(0)).is_some()));
    }
}

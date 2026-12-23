//! One row of an item's details: its text, and where a card says it.

use std::borrow::Cow;

/// One row of an item's details: a name, a text in the unit given, marked when it tells why the item is of its class.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// What the row tells: `outcome`.
    pub name: Cow<'static, str>,
    /// Its value as text, without its unit.
    pub text: String,
    /// The unit of [Self::text]; empty for none.
    pub unit: Cow<'static, str>,
    /// It tells why the item is of its class: a lane marks it with the class's colour.
    pub marked: bool,
    /// Where a card says it.
    pub place: Place,
}

/// Where a card says a [Row]: a card has room for its title, one value at the title's right and three rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Place {
    /// A row, where the main ones leave room.
    #[default]
    Rest,
    /// A row before the others: what the item is looked up for.
    Main,
    /// Nowhere: the title says it.
    Title,
    /// At the title's right, read as the tone.
    Key(Tone),
}

/// How the value at a card's title reads: its colour, beside a word that says the same.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    /// Nothing to look at.
    #[default]
    Plain,
    /// Not as asked, but no fault: a cancelled command.
    Warn,
    /// Trouble: a refused command, a chip that did not answer.
    Error,
}

impl Row {
    /// A row `name` with `text`, without a unit or a mark, in the card where the main rows leave room.
    pub(crate) fn new(name: impl Into<Cow<'static, str>>, text: String) -> Self {
        Self {
            name: name.into(),
            text,
            unit: Cow::Borrowed(""),
            marked: false,
            place: Place::Rest,
        }
    }

    /// Gives the row the unit `unit`.
    pub fn unit(&mut self, unit: impl Into<Cow<'static, str>>) -> &mut Self {
        self.unit = unit.into();
        self
    }

    /// Marks the row as telling the item's class.
    pub fn mark(&mut self) -> &mut Self {
        self.marked = true;
        self
    }

    /// Makes the row one of the item's main ones, which a card shows first.
    pub fn main(&mut self) -> &mut Self {
        self.place = Place::Main;
        self
    }

    /// Says the title holds the row's value already.
    pub fn in_title(&mut self) -> &mut Self {
        self.place = Place::Title;
        self
    }

    /// Puts the row's value at the title's right: a size, a level.
    pub fn key(&mut self) -> &mut Self {
        self.outcome(Tone::Plain)
    }

    /// Puts the row's value at the title's right, read as `tone`: how a call ended.
    pub fn outcome(&mut self, tone: Tone) -> &mut Self {
        self.place = Place::Key(tone);
        self
    }
}

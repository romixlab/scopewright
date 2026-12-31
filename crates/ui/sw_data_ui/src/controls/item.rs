//! What the bar over a chart is made of.

use ve_theme::segments::Picture;

/// A tool of the bar over a chart: the one who has the chart is told which was clicked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tool {
    /// The menu of the kinds of chart.
    Kind,
    /// The menu of the steps that run on the table.
    Steps,
    /// The inputs of a chart of the sciences.
    Inputs,
    /// Draws a place, a region or a band.
    AddDrawn,
    /// The menu of all that is drawn.
    ListDrawn,
    RemoveDrawn,
    UndoDrawn,
    RedoDrawn,
    /// Shows the tables of a family over each other.
    Overlay,
    /// Shows the tables of a family less one of them.
    Difference,
    /// The menu of the table that the others are compared to.
    Reference,
    /// The menu of the column that tables are compared in.
    Column,
    ReadAgain,
    Contours,
    Cut,
    /// The menu of the axis that a cut runs along.
    CutAlong,
    /// The menu of the tables whose columns can be drawn too.
    AddCurve,
    SameHeight,
    Stack,
    Reset,
    FitAll,
    FineLines,
    /// Shows the chart and the rows.
    Both,
    ChartAlone,
    RowsAlone,
    Export,
    /// The menu of a group that is folded.
    Folded,
}

/// What a click on an item does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Act {
    Press,
    /// Turns it on or off; whether it is on.
    Toggle(bool),
    /// Takes it in the place of its neighbours; whether it is the one taken.
    Choice(bool),
    /// Opens its menu.
    Menu,
}

impl Act {
    /// Whether both stand in one section of a bar.
    pub(super) fn is_like(self, other: Self) -> bool {
        core::mem::discriminant(&self) == core::mem::discriminant(&other)
    }

    /// Whether it is on.
    pub(super) const fn is_on(self) -> bool {
        matches!(self, Self::Toggle(true) | Self::Choice(true))
    }
}

/// A button of the bar.
#[derive(Debug, Clone)]
pub(crate) struct Item {
    pub(super) tool: Tool,
    pub(super) act: Act,
    pub(super) picture: Picture,
    pub(super) name: String,
    pub(super) about: String,
    /// What stands beside the picture while there is room.
    pub(super) text: Option<String>,
    /// Whether the text stays without that room.
    pub(super) keeps_text: bool,
    /// The widest that the text gets.
    pub(super) holds: Option<String>,
    pub(super) off: Option<String>,
}

impl Item {
    /// The button of `tool`: `name` is what it is called and `about` what a click does.
    pub(crate) fn new((tool, act): (Tool, Act), picture: Picture, name: impl Into<String>, about: impl Into<String>) -> Self {
        Self {
            tool,
            act,
            picture,
            name: name.into(),
            about: about.into(),
            text: None,
            keeps_text: false,
            holds: None,
            off: None,
        }
    }

    /// With `text` beside the picture while there is room for it.
    #[must_use]
    pub(crate) fn text(self, text: impl Into<String>) -> Self {
        Self { text: Some(text.into()), ..self }
    }

    /// With the number `text` beside the picture always, in the room that `widest` takes.
    #[must_use]
    pub(crate) fn number(self, text: String, widest: String) -> Self {
        Self { text: Some(text), keeps_text: true, holds: Some(widest), ..self }
    }

    /// Off while `why` says a reason.
    #[must_use]
    pub(crate) fn off_because(self, why: Option<impl Into<String>>) -> Self {
        Self { off: why.map(Into::into), ..self }
    }
}

/// How much of the bar is folded; each level folds what those before it fold too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Level {
    /// Nothing.
    Texts,
    /// The texts are gone, the pictures stay.
    Pictures,
    /// What lifts the curves is one menu.
    Heights,
    /// The choice between the chart and the rows is one menu.
    Sides,
    /// What only this kind of chart has is one menu.
    Case,
}

impl Level {
    pub(super) const ALL: [Self; 5] = [Self::Texts, Self::Pictures, Self::Heights, Self::Sides, Self::Case];
}

/// The button that a group becomes where there is no room for it.
#[derive(Debug, Clone)]
pub(crate) struct Fold {
    pub(crate) name: &'static str,
    pub(crate) picture: Picture,
    pub(crate) about: &'static str,
    /// The first level at which it is folded.
    pub(crate) from: Level,
}

/// Buttons about one thing.
#[derive(Debug, Clone)]
pub(crate) struct Group {
    pub(super) id: &'static str,
    pub(super) items: Vec<Item>,
    pub(super) fold: Option<Fold>,
    pub(super) is_at_end: bool,
}

impl Group {
    /// `items` as the group `id`.
    pub(crate) const fn new(id: &'static str, items: Vec<Item>) -> Self {
        Self { id, items, fold: None, is_at_end: false }
    }

    /// It becomes the button `fold` where the bar is short of room.
    #[must_use]
    pub(crate) fn folds(self, fold: Fold) -> Self {
        Self { fold: Some(fold), ..self }
    }

    /// It stands at the right end of the bar.
    #[must_use]
    pub(crate) fn at_end(self) -> Self {
        Self { is_at_end: true, ..self }
    }

    /// Every item off with the reason `why`, those that are off already with their own.
    #[must_use]
    pub(crate) fn off_because(mut self, why: Option<&str>) -> Self {
        if let Some(why) = why {
            for item in self.items.iter_mut().filter(|item| item.off.is_none()) {
                item.off = Some(why.to_owned());
            }
        }
        self
    }

    pub(super) fn is_folded(&self, level: Level) -> bool {
        self.fold.as_ref().is_some_and(|fold| level >= fold.from)
    }
}

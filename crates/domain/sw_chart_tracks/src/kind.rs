//! The kinds of charts that open from recorded tracks.

/// A kind of chart that opens from recorded tracks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ChartKind {
    /// Messages between partners as arrows on their time.
    MessageLadder,
    /// How long answers took: their distribution, and each on its time.
    AnswerTimes,
    /// How much of the time a bus is taken, and by whom.
    BusLoad,
}

impl ChartKind {
    /// Every kind, in the order of a menu.
    pub const ALL: [Self; 3] = [Self::MessageLadder, Self::AnswerTimes, Self::BusLoad];

    /// Its name in a document, the one `charts.kinds` lists.
    pub const fn name(self) -> &'static str {
        match self {
            Self::MessageLadder => "message_ladder",
            Self::AnswerTimes => "answer_times",
            Self::BusLoad => "bus_load",
        }
    }

    /// The kind called `name` in a document.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether its axis across is the time of the session.
    pub const fn has_time_across(self) -> bool {
        matches!(self, Self::BusLoad)
    }

    /// What a menu and a tile call it.
    pub const fn title(self) -> &'static str {
        match self {
            Self::MessageLadder => "Message ladder",
            Self::AnswerTimes => "Answer times",
            Self::BusLoad => "Bus load",
        }
    }

    /// What it shows, for a tooltip.
    pub const fn about(self) -> &'static str {
        match self {
            Self::MessageLadder => {
                "Each message as an arrow from its sender to its receiver, on their time: answers, tries and faults. Long silences are \
                 folded."
            }
            Self::AnswerTimes => {
                "How long answers took: how many took how long, the percentiles, and each answer at the time of its question. The slowest \
                 are named."
            }
            Self::BusLoad => "How much of the time the bus is taken, and by whom, in windows of time.",
        }
    }
}

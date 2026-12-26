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
    /// How far each edge of a signal is from its place on an even clock.
    EdgeTiming,
    /// Every bit of a signal over the others.
    Eye,
    /// The share of wrong bits over the moment at which they are sampled.
    Bathtub,
    /// The symbols of a digital modulation over the points they should be at.
    Constellation,
    /// The spectrum of a signal against the limit it has to keep to.
    SpectralMask,
    /// The spectrum of a signal over time.
    Waterfall,
}

impl ChartKind {
    /// Every kind, in the order of a menu.
    pub const ALL: [Self; 9] = [
        Self::MessageLadder,
        Self::AnswerTimes,
        Self::BusLoad,
        Self::EdgeTiming,
        Self::Eye,
        Self::Bathtub,
        Self::Constellation,
        Self::SpectralMask,
        Self::Waterfall,
    ];

    /// Its name in a document, the one `charts.kinds` lists.
    pub const fn name(self) -> &'static str {
        match self {
            Self::MessageLadder => "message_ladder",
            Self::AnswerTimes => "answer_times",
            Self::BusLoad => "bus_load",
            Self::EdgeTiming => "edge_timing",
            Self::Eye => "eye",
            Self::Bathtub => "bathtub",
            Self::Constellation => "constellation",
            Self::SpectralMask => "spectral_mask",
            Self::Waterfall => "waterfall",
        }
    }

    /// The kind called `name` in a document.
    pub fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }

    /// Whether the axis across of its first pane is the time of the session.
    pub const fn has_time_across(self) -> bool {
        matches!(self, Self::BusLoad | Self::EdgeTiming)
    }

    /// Whether it is of the edges of a signal, not of messages.
    pub const fn is_of_timing(self) -> bool {
        matches!(self, Self::EdgeTiming | Self::Eye | Self::Bathtub)
    }

    /// Whether it is of a radio signal: of its symbols or its spectrum.
    pub const fn is_of_radio(self) -> bool {
        matches!(self, Self::Constellation | Self::SpectralMask | Self::Waterfall)
    }

    /// Most tracks it reads.
    pub const fn tracks_max(self) -> usize {
        match self {
            Self::MessageLadder | Self::AnswerTimes => crate::TRACKS_MAX,
            // the signal and its clock line
            Self::Eye => 2,
            Self::BusLoad | Self::EdgeTiming | Self::Bathtub | Self::Constellation | Self::SpectralMask | Self::Waterfall => 1,
        }
    }

    /// What a menu and a tile call it.
    pub const fn title(self) -> &'static str {
        match self {
            Self::MessageLadder => "Message ladder",
            Self::AnswerTimes => "Answer times",
            Self::BusLoad => "Bus load",
            Self::EdgeTiming => "Edge timing",
            Self::Eye => "Eye",
            Self::Bathtub => "Bathtub",
            Self::Constellation => "Constellation",
            Self::SpectralMask => "Spectrum and mask",
            Self::Waterfall => "Waterfall",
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
            Self::EdgeTiming => {
                "How steady a clock or data are: how late each edge is against an even clock, or how long each period is, with the \
                 distribution beside it."
            }
            Self::Eye => "Every bit of a signal over the others: how open the eye is, and which bits touch a mask.",
            Self::Bathtub => {
                "The share of wrong bits over the moment at which a bit is sampled, counted from the edges and carried on by a fit of \
                 their jitter."
            }
            Self::Constellation => {
                "The symbols of a digital modulation over the points they should be at, the error of each, and which fault it comes from. \
                 It needs I and Q."
            }
            Self::SpectralMask => "The mean spectrum of a signal, and where it goes over the limit of a mask, by how much.",
            Self::Waterfall => {
                "The spectrum of a signal over time: which frequencies are used when. The spectrum of the row under the pointer is drawn \
                 above."
            }
        }
    }
}

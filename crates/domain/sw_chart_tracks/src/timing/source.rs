//! Where the edges of a chart of timing come from.

use crate::progress::{Progress, READ_A_STEP};
use crate::timing::signal::{Held, Level, Signal};
use crate::timing::wire::Wire;
use crate::{ChartKind, EdgesTaken, NoChart, Spec, TimingSettings};
use eventfull_chart_inputs::{EdgesRead, ItemAt};
use eventfull_core::{ItemsOwned, TrackKindOwned};
use eventfull_edges::Direction;
use eventfull_store::JoinedRun;
use sw_api_types::TrackId;
use sw_capture::{Tick, TickSpan};
use ww_self::signature::Resolve;
use ww_si::Count;
use ww_tape::bank::LevelsDefOwned;
use ww_tape::{Ends, TrackDefOwned};

/// The lanes of a chart of timing.
pub(crate) struct Lanes {
    /// The signal, or the edges.
    pub(crate) main: (TrackId, Source),
    /// The clock line of an eye.
    pub(crate) clock: Option<(TrackId, Source)>,
}

impl Lanes {
    /// The read of what `spec` names in `held`, over `span` of the tracks' clock.
    pub(crate) fn new(held: &JoinedRun, spec: &Spec, span: Option<TickSpan>, resolve: Resolve<'_, '_>) -> Result<Self, NoChart> {
        let settings = &spec.settings.timing;
        let source = |track: TrackId, settings: &TimingSettings| {
            let read = Source::new(held, (track, settings), (spec.kind, span), resolve)?;
            Ok::<_, NoChart>((track, read))
        };
        let clock_of = |track: TrackId| held.run().chain_of(track).described().track_by_id(track).map(|def| def.clock);
        let main = spec.from.first().ok_or(NoChart::NoTrack)?.track.track;
        let clock = match spec.from.get(1).map(|from| from.track.track) {
            Some(track) if clock_of(track) != clock_of(main) => {
                let why = "The clock line was recorded on another clock than the signal: their times cannot be compared.";
                return Err(NoChart::Lacks(spec.kind, why));
            }
            Some(track) => Some(source(track, &settings.of_clock())?),
            None => None,
        };
        Ok(Self { main: source(main, settings)?, clock })
    }

    /// Reads what the lanes have sealed since the last call.
    pub(crate) fn read(&mut self, held: &JoinedRun, progress: &Progress) -> Result<(), NoChart> {
        for (track, source) in core::iter::once(&mut self.main).chain(self.clock.as_mut()) {
            source.read((held, *track), progress)?;
        }
        Ok(())
    }
}

/// What `def` lacks for a chart of timing of `kind`.
pub(crate) fn lacks(def: &TrackDefOwned, kind: ChartKind) -> Option<&'static str> {
    match (&def.kind, &def.items) {
        (TrackKindOwned::Series(series), ItemsOwned::Numbers { element, .. }) => match element.parts.0 {
            _ if !series.axes.is_empty() => Some("This lane is a picture of cells, not a signal over time."),
            _ if series.media.is_some() => Some("The samples of this lane are in a sound file, not in the project."),
            1 => None,
            _ => Some("The samples of this lane are complex: they do not rise or fall."),
        },
        (TrackKindOwned::Levels(bank), _) => bank_lacks(bank, kind),
        (TrackKindOwned::Events(events), _) => items_lack(events.ends, def.repeat.state().is_some(), kind),
        _ => Some("This lane holds no signal."),
    }
}

/// What the signals of `bank` lack for a chart of timing of `kind`.
fn bank_lacks(bank: &LevelsDefOwned, kind: ChartKind) -> Option<&'static str> {
    if kind == ChartKind::Eye {
        return Some("An eye is of the samples of a signal, and this lane holds changes between 0 and 1.");
    }
    let has_wire = bank.signals.iter().any(|signal| signal.width.0 == 1);
    (!has_wire).then_some("This lane holds buses alone, and an edge is of a single wire.")
}

/// What items that end as `ends` says lack for a chart of timing of `kind`; `is_state`: each is a state that lasts.
fn items_lack(ends: Ends, is_state: bool, kind: ChartKind) -> Option<&'static str> {
    if kind == ChartKind::Eye {
        Some("An eye is of the samples of a signal, and this lane holds items.")
    } else if is_state {
        Some("This lane holds a state that lasts, not edges.")
    } else if ends == Ends::Instants {
        None
    } else {
        Some("These items last a while, and an edge is an instant.")
    }
}

/// A lane read for its timing.
pub(crate) enum Source {
    /// Items: each start is an edge.
    Items {
        read: Box<EdgesRead>,
        /// Whether a direction was looked for that the items do not tell.
        is_undirected: bool,
    },
    /// Samples, in which the edges are found.
    Signal(Box<Signal>),
    /// A signal of a bank: each change is an edge.
    Wire(Box<Wire>),
}

/// The edges of a source.
pub(crate) struct Edges {
    /// Their moments, in seconds from [Self::origin].
    pub(crate) times: Vec<f64>,
    /// The item each is the start of; empty for edges found in samples.
    pub(crate) items: Vec<ItemAt>,
    pub(crate) origin: Tick,
    /// The level they cross, found in samples.
    pub(crate) level: Option<f64>,
    /// What was left out, for a person.
    pub(crate) notes: Vec<String>,
}

impl Source {
    /// A read of `track` over `span` of its clock, which has read nothing yet.
    pub(crate) fn new(
        held: &JoinedRun,
        (track, settings): (TrackId, &TimingSettings),
        (kind, span): (ChartKind, Option<TickSpan>),
        resolve: Resolve<'_, '_>,
    ) -> Result<Self, NoChart> {
        let chain = held.run().chain_of(track);
        let def = chain.described().track_by_id(track).ok_or(NoChart::NoTrack)?;
        if matches!(def.kind, TrackKindOwned::Series(_)) {
            return Ok(Self::Signal(Box::new(Signal::new(chain, (track, settings.channel), span)?)));
        }
        if matches!(def.kind, TrackKindOwned::Levels(_)) {
            return Ok(Self::Wire(Box::new(Wire::new(held.run(), (track, settings.channel), (kind, span))?)));
        }
        Self::of_items(held, (track, settings), span, resolve)
    }

    /// A read of the items of `track` over `span` of its clock, each start an edge.
    fn of_items(
        held: &JoinedRun,
        (track, settings): (TrackId, &TimingSettings),
        span: Option<TickSpan>,
        resolve: Resolve<'_, '_>,
    ) -> Result<Self, NoChart> {
        let direction = match settings.taken() {
            EdgesTaken::Rising => Direction::Rising,
            EdgesTaken::Falling => Direction::Falling,
            EdgesTaken::Both => Direction::Both,
        };
        let (read, is_undirected) = match EdgesRead::new(held, track, (direction, span), resolve) {
            // nobody asked for a direction, and these items have none
            Err(eventfull_chart_inputs::Error::NoDirection) if settings.edges.is_none() => {
                (EdgesRead::new(held, track, (Direction::Both, span), resolve)?, true)
            }
            read => (read?, false),
        };
        Ok(Self::Items { read: Box::new(read), is_undirected })
    }

    /// Reads what the lane has sealed since the last call.
    pub(crate) fn read(&mut self, (held, track): (&JoinedRun, TrackId), progress: &Progress) -> Result<(), NoChart> {
        match self {
            Self::Signal(signal) => signal.read(held.run().chain_of(track), progress),
            Self::Wire(wire) => wire.read(held.run(), track, progress),
            Self::Items { read, .. } => loop {
                if progress.is_stopped() {
                    return Err(NoChart::Stopped);
                }
                let step = read.step(held, READ_A_STEP)?;
                progress.add(Count::new(step.read));
                if step.ahead == 0 {
                    return Ok(());
                }
            },
        }
    }

    /// The edges `taken` of what was read.
    pub(crate) fn edges(&self, settings: &TimingSettings, taken: EdgesTaken) -> Result<Edges, NoChart> {
        match self {
            Self::Items { read, is_undirected } => {
                let edges = read.edges();
                let mut notes = Vec::new();
                if *is_undirected {
                    notes.push("These items do not say whether they rise or fall: each start counts as an edge.".to_owned());
                }
                if edges.left > 0 {
                    notes.push(format!("{} later items are left out: select a shorter span.", edges.left));
                }
                if edges.unread > 0 {
                    notes.push(format!("{} items did not read.", edges.unread));
                }
                Ok(Edges {
                    times: edges.times.clone(),
                    items: edges.items.clone(),
                    origin: edges.origin,
                    level: None,
                    notes,
                })
            }
            Self::Wire(wire) => Ok(Edges {
                times: wire.times(taken),
                items: Vec::new(),
                origin: wire.origin(),
                level: None,
                notes: wire.notes(),
            }),
            Self::Signal(signal) => {
                let held = signal.held();
                let level = held.level(settings)?;
                let times = held.edges(level, taken, None);
                Ok(Edges {
                    notes: signal_notes(signal, (times.len(), level)),
                    times,
                    items: Vec::new(),
                    origin: held.origin(),
                    level: level.map(|level| level.at),
                })
            }
        }
    }
}

/// At which `level` so many `edges` were found in `signal`, and what of it is left out.
pub(crate) fn signal_notes(signal: &Signal, (edges, level): (usize, Option<Level>)) -> Vec<String> {
    let mut notes = Vec::new();
    if let Some(level) = level {
        let unit = signal.held().unit();
        let how = if level.is_found {
            ", midway between the lowest and the highest sample"
        } else {
            ""
        };
        let (at, past) = (unit.text(level.at), unit.text(level.hysteresis));
        notes.push(format!("An edge crosses {at}{how}, and goes {past} past it."));
    }
    if signal.is_cut() {
        notes.push(format!(
            "The chart is of the first {} samples, the most it holds: select a shorter span for others.",
            signal.held().len()
        ));
    }
    if Held::is_full(edges) {
        notes.push(format!(
            "The chart is of the first {edges} edges, the most it takes: select a shorter span for others."
        ));
    }
    notes
}

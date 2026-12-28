//! The samples of a radio signal: complex ones, two channels that are I and Q, or one real channel.

use crate::progress::Progress;
use crate::radio::RadioSettings;
use crate::timing::{Held, Signal};
use crate::{ChartKind, NoChart, Spec};
use eventfull_core::{ItemsOwned, TrackKindOwned};
use eventfull_store::HeldRun;
use sw_api_types::TrackId;
use sw_capture::TickSpan;
use ww_tape::TrackDefOwned;
use ww_tape::samples::Scalar;

/// The lane of a chart of a radio signal.
pub(crate) struct Lanes {
    pub(crate) track: TrackId,
    main: Signal,
    /// The channel that is Q, where I and Q are two channels.
    quadrature: Option<Signal>,
    /// The two channels, from 0.
    channels: [Option<u32>; 2],
}

/// Samples without a gap between them.
#[derive(Clone, Copy)]
pub(crate) struct Stretch<'l> {
    /// The moment of the first, in seconds from [Held::origin].
    pub(crate) start: f64, // spirit-level: allow(C0033) seconds, in the plain numbers of a chart's columns
    /// The samples, or their I.
    pub(crate) real: &'l [f32],
    /// Their Q; `None` for real ones.
    pub(crate) imaginary: Option<&'l [f32]>,
}

/// What `def` lacks for a chart of a radio signal of `kind`.
pub(crate) fn lacks(def: &TrackDefOwned, kind: ChartKind) -> Option<&'static str> {
    let (TrackKindOwned::Series(series), ItemsOwned::Numbers { element, .. }) = (&def.kind, &def.items) else {
        return Some("This chart is of the samples of a signal, and this lane holds items.");
    };
    if !series.axes.is_empty() {
        return Some("This lane is a picture of cells, not a signal over time.");
    }
    if series.media.is_some() {
        return Some("The samples of this lane are in a sound file, not in the project.");
    }
    if element.scalar() == Scalar::Bool {
        return Some("This lane holds bits, and this chart is of an analog signal.");
    }
    match element.parts.0 {
        1 if kind == ChartKind::Constellation && series.channels.0 < 2 => {
            Some("A constellation needs I and Q: complex samples, or a lane with two channels.")
        }
        1 | 2 => None,
        _ => Some("The samples of this lane are neither real nor complex."),
    }
}

impl Lanes {
    /// The read of what `spec` names in `held`, over `span` of the track's clock.
    pub(crate) fn new(held: &HeldRun, spec: &Spec, span: Option<TickSpan>) -> Result<Self, NoChart> {
        let settings: &RadioSettings = &spec.settings.radio;
        let track = spec.from.first().ok_or(NoChart::NoTrack)?.track.track;
        let chain = held.chain_of(track);
        let main = Signal::of_any(chain, (track, settings.channel), span)?;
        let next = (spec.kind == ChartKind::Constellation).then(|| settings.channel.saturating_add(1));
        let channel = settings.quadrature.or(next).filter(|_| !main.held().is_complex());
        let quadrature = channel.map(|channel| Signal::of_any(chain, (track, channel), span)).transpose()?;
        Ok(Self {
            track,
            channels: [Some(settings.channel), channel],
            main,
            quadrature,
        })
    }

    /// Reads what the lane has sealed since the last call.
    pub(crate) fn read(&mut self, held: &HeldRun, progress: &Progress) -> Result<(), NoChart> {
        let chain = held.chain_of(self.track);
        self.main.read(chain, progress)?;
        self.quadrature.as_mut().map_or(Ok(()), |signal| signal.read(chain, progress))
    }

    /// The samples, or their I.
    pub(crate) const fn held(&self) -> &Held {
        self.main.held()
    }

    /// Whether its samples have a Q.
    pub(crate) const fn is_complex(&self) -> bool {
        self.quadrature.is_some() || self.main.held().is_complex()
    }

    /// The stretches without a gap, in order.
    pub(crate) fn stretches(&self) -> impl Iterator<Item = Stretch<'_>> {
        let held = self.main.held();
        (0..held.stretches()).filter_map(move |n| {
            let (piece, real, own) = held.stretch(n)?;
            let Some(second) = &self.quadrature else {
                return Some(Stretch { start: piece.start, real, imaginary: own });
            };
            // both channels are of one track: their stretches are the same
            let (_, imaginary, _) = second.held().stretch(n)?;
            let len = real.len().min(imaginary.len());
            Some(Stretch {
                start: piece.start,
                real: real.get(..len)?,
                imaginary: imaginary.get(..len),
            })
        })
    }

    /// Which samples were read, for a person.
    pub(crate) fn notes(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if let [Some(i), Some(q)] = self.channels {
            notes.push(format!("Channel {} is taken as I and channel {} as Q.", i + 1, q + 1));
        }
        if self.main.is_cut() {
            notes.push(format!(
                "The chart is of the first {} samples, the most it holds: select a shorter span for others.",
                self.held().len()
            ));
        }
        notes
    }
}

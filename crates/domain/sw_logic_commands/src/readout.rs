//! A finished capture read out of the device, sample by sample in either of the two encodings.

use crate::analyzer::Analyzer;
use crate::failure::Failure;
use sw_logic::{TakeWriter, Toggles, raw};
use wire_weaver::CallContext;
use ww_logic_analyzer::{Encoding, LaCapabilitiesOwned, RawLayout, SampleRange};
use ww_si::units::Sample;
use ww_si::{Count, Index};

/// How the samples are read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// As words of all channels.
    Raw,
    /// As the edges of each channel.
    Transitions,
}

impl Way {
    /// The one that suits an analyzer that `can` do so much: what it stores, where it gives that. `None` when it gives
    /// neither.
    pub(crate) fn of(can: &LaCapabilitiesOwned) -> Option<Self> {
        match (can.raw, can.transitions) {
            (true, true) if can.storage == Encoding::Transitions => Some(Self::Transitions),
            (true, _) => Some(Self::Raw),
            (false, true) => Some(Self::Transitions),
            (false, false) => None,
        }
    }
}

/// A finished capture in the device.
pub(crate) struct Readout<'a> {
    pub(crate) analyzer: &'a Analyzer,
    pub(crate) cx: &'a CallContext,
    pub(crate) way: Way,
    /// The bits of its raw words.
    pub(crate) layout: RawLayout,
    pub(crate) channels: usize,
    pub(crate) samples: Count<Sample, u32>,
}

impl Readout<'_> {
    /// Writes all samples to `writer`. `go` is asked after each piece, with the sample it got to, and breaks off by an error.
    ///
    /// # Errors
    ///
    /// [Failure] when the device or the store does not go on, or `go` says so.
    pub(crate) async fn write(
        &self,
        writer: &mut TakeWriter,
        go: impl FnMut(Index<Sample, u32>) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        match self.way {
            Way::Raw => self.write_raw(writer, go).await,
            Way::Transitions => self.write_transitions(writer, go).await,
        }
    }

    async fn write_raw(
        &self,
        writer: &mut TakeWriter,
        mut go: impl FnMut(Index<Sample, u32>) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let width = raw::width_of(self.layout, self.channels)?;
        let (mut next, mut levels) = (Index::new(0), Vec::new());
        while next.get() < self.samples.get() {
            let asked = SampleRange { first: next, count: Count::new(self.samples.get() - next.get()) };
            let chunk = self.analyzer.read_raw(self.cx, asked).await.map_err(Failure::Device)?.map_err(Failure::Refused)?;
            levels.clear();
            next = raw::levels(&chunk, asked, (width, self.channels), &mut levels)?;
            writer.push(&levels).await?;
            go(next)?;
        }
        Ok(())
    }

    async fn write_transitions(
        &self,
        writer: &mut TakeWriter,
        mut go: impl FnMut(Index<Sample, u32>) -> Result<(), Failure>,
    ) -> Result<(), Failure> {
        let mut toggles = Toggles::new(self.channels, self.samples);
        let mut levels = Vec::new();
        loop {
            while let Some(wanted) = toggles.wanted() {
                let chunk = self.analyzer.read_transitions(self.cx, wanted).await.map_err(Failure::Device)?;
                toggles.take(&chunk.map_err(Failure::Refused)?)?;
            }
            levels.clear();
            let next = toggles.levels(&mut levels);
            if levels.is_empty() {
                return Ok(());
            }
            writer.push(&levels).await?;
            go(next)?;
        }
    }
}

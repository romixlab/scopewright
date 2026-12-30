//! The channels of a series as an export names them.

use super::Layout;
use eventfull_export_host::api::ChannelOwned;
use sw_reader::unit_of;
use ww_tape::samples::Scalar;

impl Layout {
    /// Values side by side in one frame: each channel written, and of a complex one its two parts.
    pub(super) fn lanes(&self) -> Vec<usize> {
        let parts = self.parts();
        self.channels
            .iter()
            .flat_map(|channel| (0..parts).map(move |part| channel * parts + part))
            .collect()
    }

    /// Numbers of one channel in a sample: 2 for I and Q.
    pub(super) fn parts(&self) -> usize {
        self.runs.first().map_or(1, |run| run.samples.parts())
    }

    /// A column of the contract for each number of a frame that is written.
    pub(super) fn columns(&self) -> Vec<ChannelOwned> {
        let parts = self.parts();
        let part = |lane: usize| {
            if parts == 2 {
                [" I", " Q"].get(lane % parts).copied()
            } else {
                None
            }
        };
        let column = |lane: usize| self.column(lane / parts, part(lane).unwrap_or_default());
        self.lanes().into_iter().filter_map(column).collect()
    }

    /// Channel `channel` as the contract names it, with `part` after its name; `None` without a run.
    pub(super) fn column(&self, channel: usize, part: &str) -> Option<ChannelOwned> {
        let run = self.runs.first()?;
        let sound = sw_sound::is_sound(run.samples.def());
        let name = sw_sound::channel_name(channel, (run.samples.channels(), sound));
        let mut about = Vec::new();
        if run.samples.scalar() == Scalar::Bool {
            about.push("A boolean: 1 for true, 0 for false.");
        }
        if self.scaling.rounded {
            about.push("Scaled to 64-bit floating point: the stored numbers have no one exact scale.");
        }
        Some(ChannelOwned {
            name: format!("{name}{part}"),
            unit: unit_of(run.samples.def()),
            description: about.join(" "),
            scale: self.scaling.scale,
        })
    }
}

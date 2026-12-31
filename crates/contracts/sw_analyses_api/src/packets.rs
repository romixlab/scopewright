//! A packet lane (NET-7): the packets of a capture that pass a display filter, on a lane of their own.

use crate::JobId;
use sw_api_types::{TimeRange, TrackRef};
use ww_api::prelude::*;
use ww_si::Count;
use ww_si::units::Event;

/// Most results of packet lanes a session keeps: a part per run of each lane (TL-244).
pub const PACKET_LANES_MAX: usize = 64;
/// Longest display filter of a packet lane, in bytes: as long as `net.packets` takes it.
pub const PACKET_LANE_FILTER_MAX: usize = 1024;
/// Longest label of a packet lane, in bytes.
pub const PACKET_LANE_LABEL_MAX: usize = 64;

/// How a packet lane is made: the frames of a capture that pass a display filter, as they are.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq, Eq))]
pub struct PacketsSettings<'i> {
    /// The display filter, as `net.packets` takes it: `udp.port == 53`, `tcp.stream == 3`. `net.fields` lists what it names.
    pub filter: MaxLen<&'i str, PACKET_LANE_FILTER_MAX>,
    /// The track's label, its lane's title: "DNS". `None`: the filter.
    pub label: Option<MaxLen<&'i str, PACKET_LANE_LABEL_MAX>>,
}

#[cfg(feature = "std")]
impl PacketsSettingsOwned {
    /// Why the settings are refused, whatever the filter says; `None` when they are taken. The filter is read when the
    /// lane begins, which answers what is wrong with it and where.
    #[must_use]
    pub fn refused(&self) -> Option<&'static str> {
        if self.label.as_ref().is_some_and(|label| label.is_empty()) {
            return Some("the label is empty");
        }
        self.filter.trim().is_empty().then_some("the filter is empty, which every packet passes")
    }
}

/// A part of a packet lane the session made: its input, its settings and the job that fills it.
#[derive_shrink_wrap(borrowed, owned(feature = "std"), derive(Debug, Clone, PartialEq))]
pub struct PacketsInfo<'i> {
    /// The frames track it reads.
    pub input: TrackRef,
    /// Which of the packet lanes of `input`'s track it is a part of (TL-249).
    pub lane: crate::ResultLane,
    /// What it passes.
    pub settings: PacketsSettings<'i>,
    /// The job that fills it: `session.jobs.one` tells how far it got. `None` for a result found again in an opened
    /// project.
    pub job: Option<JobId>,
    /// Packets written so far: those of the input that passed.
    pub packets: Count<Event, u64>,
    /// The span of session time it reads alone, a span analysis's (TL-255): its lane covers that span and no more.
    /// `None` for one over every run whole.
    pub span: Option<TimeRange>,
    /// Its frames track, which `net.packets` reads as it does the input. Its `tape` is the result's own run, which
    /// `session.tapes.list` does not list.
    pub output: TrackRef,
}

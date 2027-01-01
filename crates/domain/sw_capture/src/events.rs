//! The shape of an events track the app makes: its label, dimensions and item type.

use eventfull_core::{Ends, EventsDef, ItemsOwned, TrackKindOwned, TypeRefOwned, WireVersion};
use sw_track_defs::TRACK_KEY_ROOT;
use ww_tape::{ClockNum, DimensionOwned, Segment, TrackDefOwned, TrackNum, TrackRepeat};
use ww_version::FullVersion;

/// The shape of an events track: where it sits, what it holds.
#[derive(Clone, Copy, Debug)]
pub struct EventsTrack<'a> {
    /// The track's label, also the first segment of its key.
    pub label: &'a str,
    /// What tells it from the other tracks of its label, in ascending order of name.
    pub dimensions: &'a [(&'a str, &'a str)],
    /// The crate of its item type, with that crate's version.
    pub item_crate: FullVersion<'a>,
    /// The item type's path in that crate.
    pub item_path: &'a str,
    /// The wire version of the item type's crate: a stable line, `w1.0` or later, as the store refuses `w0`.
    pub item_wire: WireVersion,
    /// Spans (start and end) or instants.
    pub spans: bool,
}

impl EventsTrack<'_> {
    /// The track's definition as number `number` on clock `clock`, its item type defined by the bundle of API hash
    /// `bundle`: empty for none. Its items repeat as `repeat` says.
    pub fn def(&self, (number, clock): (u32, u32), repeat: TrackRepeat, bundle: &[u8]) -> TrackDefOwned {
        let mut segments = vec![Segment::Name(self.label)];
        segments.extend(self.dimensions.iter().map(|(_, value)| Segment::Name(value)));
        TrackDefOwned {
            number: TrackNum::new(number),
            key: ww_tape::track_key(TRACK_KEY_ROOT, &segments),
            clock: ClockNum::new(clock),
            dimensions: self
                .dimensions
                .iter()
                .map(|(name, value)| DimensionOwned { name: (*name).into(), value: (*value).into() })
                .collect(),
            items: ItemsOwned::ShrinkWrap(TypeRefOwned {
                bundle: bundle.to_vec(),
                krate: self.item_crate.make_owned(),
                path: self.item_path.into(),
                wire: Some(self.item_wire),
            }),
            label: self.label.into(),
            repeat,
            kind: TrackKindOwned::Events(EventsDef {
                ends: if self.spans { Ends::Spans } else { Ends::Instants },
                flags: false,
            }),
            owner: [0; 32],
            relations: Vec::new(),
            defined_twice: false,
        }
    }
}

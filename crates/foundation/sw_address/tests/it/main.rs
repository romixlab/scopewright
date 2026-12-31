//! Links to places, written and read as a person, a chat or a newer version leaves them.

mod corpus;
mod fuzzed;
mod notes;
mod paths;
mod text;

use sw_address::{Clock, ClockId, Place, Span, Time, Track};
use sw_api_types::{ProjectId, RunId, TrackId, TrackRef};
use ww_si::{Index, Nanos};

/// A span on a clock, in nanoseconds.
fn span(from: i64, to: i64) -> Span {
    Span::new(Nanos::new(from), Nanos::new(to)).expect("in order")
}

/// A place with everything a link can name.
fn whole() -> Place {
    Place {
        path: Some("/home/ann/bench/Boot trace.wwt".to_owned()),
        track: Some(Track {
            name: "I2C1".to_owned(),
            at: Some(TrackRef {
                run: RunId { record: [0xab; 16], nonce: 0x11 },
                track: TrackId(0x2f),
            }),
        }),
        time: Some(Time {
            clock: Clock::Run(ClockId(0xc1)),
            at: Some(span(12_400_000_000, 13_100_000_001)),
            view: Some(span(-500_000_000, 14_000_000_000)),
        }),
        item: Some(Index::new(38)),
        layout: Some("Bring-up".to_owned()),
        ..Place::of(ProjectId([0x0f; 16]), "Boot trace")
    }
}

/// The link of [whole].
const WHOLE: &str = "scopewright:place?v=1&project=0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f&name=Boot%20trace&track=I2C1\
                     &track-id=abababababababababababababababab.0000000000000011.000000000000002f&clock=00000000000000c1\
                     &at=12.4..13.100000001&view=-0.5..14&item=38&layout=Bring-up&path=/home/ann/bench/Boot%20trace.wwt";

/// A link to that project alone.
const PROJECT: &str = "scopewright:place?v=1&project=0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f0f";

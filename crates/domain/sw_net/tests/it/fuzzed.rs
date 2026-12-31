//! Any text as a filter over any bytes as a frame, for the fuzz target `net_filter` and the replay of its corpus.
//!
//! The first line is the filter, the rest an Ethernet frame.

use sw_net::{Filter, FilterError};
use sw_net_items::{Frame, FrameNumber, LinkType};
use ww_api::prelude::{MaxLen, RefVec};
use ww_si::Bytes;

/// Reads the filter in `data` and runs it over the frame; gives whether the frame passes, `None` where nothing ran.
///
/// # Panics
///
/// When an error has a place outside the text, or a filter and its opposite agree: what the fuzzer looks for.
pub fn check(data: &[u8]) -> Option<bool> {
    let end = data.iter().position(|byte| *byte == b'\n')?;
    let (text, frame) = (data.get(..end)?, data.get(end + 1..)?);
    let text = core::str::from_utf8(text).ok()?;
    let filter = match Filter::parse(text) {
        Ok(filter) => filter,
        Err(FilterError::Wrong { at, .. } | FilterError::NotYet { at, .. }) => {
            assert!(text.is_char_boundary(at.get() as usize), "byte {} is no place in {text:?}", at.get());
            return None;
        }
    };
    let frame = Frame {
        number: FrameNumber::try_new(1).expect("from 1"),
        link: LinkType::ETHERNET,
        interface: 0,
        timed: true,
        length: Bytes::new(frame.len() as u32),
        data: MaxLen::new(RefVec::new_bytes(frame)).ok()?,
        interface_name: Some(MaxLen::new("eth0").expect("short")),
        comment: None,
    };
    let passes = filter.passes(&frame, &[]);
    // an empty filter has no opposite, and one near a limit is past it with one more
    if let Ok(opposite) = Filter::parse(&format!("not ({text})")) {
        assert_ne!(opposite.passes(&frame, &[]), passes, "{text:?} and its opposite agree");
    }
    Some(passes)
}

//! A place as the text of its link.

use crate::words::{cut, encode};
use crate::{ADDRESS_MAX, Clock, NAME_MAX, PLACE, Place, SCHEME, Time, Track, VERSION, time};
use alloc::string::{String, ToString as _};
use core::fmt;
use sw_api_types::{LAYOUT_NAME_MAX, TrackRef};

impl Place {
    /// The link to this place. A name longer than a link takes is cut; a path or a layout's name is left out then, as a part of
    /// one leads elsewhere.
    pub fn text(&self) -> String {
        let text = self.to_string();
        debug_assert!(text.len() <= ADDRESS_MAX, "each text of a link is bounded as it is written");
        text
    }
}

impl fmt::Display for Place {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{SCHEME}:{PLACE}?v={VERSION}&project={:032x}", u128::from_be_bytes(self.project.0))?;
        named(f, "name", &cut(&self.name, NAME_MAX))?;
        if let Some(track) = &self.track {
            tracked(f, track)?;
        }
        if let Some(time) = self.time {
            timed(f, time)?;
        }
        if let Some(item) = self.item {
            write!(f, "&item={}", item.get())?;
        }
        whole(f, "layout", self.layout.as_deref(), LAYOUT_NAME_MAX)?;
        whole(f, "path", self.path.as_deref(), sw_api_types::PROJECT_PATH_MAX)
    }
}

/// Writes the name of `track` and what tells it from others.
fn tracked(f: &mut fmt::Formatter<'_>, track: &Track) -> fmt::Result {
    named(f, "track", &cut(&track.name, NAME_MAX))?;
    let Some(TrackRef { run, track }) = track.at else { return Ok(()) };
    write!(f, "&track-id={:032x}.{:016x}.{:016x}", u128::from_be_bytes(run.record), run.nonce, track.0)
}

/// Writes the text `value` of `key`, unless it is empty.
fn named(f: &mut fmt::Formatter<'_>, key: &str, value: &str) -> fmt::Result {
    if value.is_empty() {
        return Ok(());
    }
    write!(f, "&{key}=")?;
    encode(f, value)
}

/// Writes `value` of `key` if a link can hold all of it, in at most `max` bytes.
fn whole(f: &mut fmt::Formatter<'_>, key: &str, value: Option<&str>, max: usize) -> fmt::Result {
    let whole = value.filter(|value| cut(value, max) == **value);
    named(f, key, whole.unwrap_or_default())
}

/// Writes the clock of `time` and its spans.
fn timed(f: &mut fmt::Formatter<'_>, time: Time) -> fmt::Result {
    match time.clock {
        Clock::Utc => f.write_str("&clock=utc")?,
        Clock::Run(clock) => write!(f, "&clock={:016x}", clock.0)?,
    }
    for (key, span) in [("at", time.at), ("view", time.view)] {
        if let Some(span) = span {
            write!(f, "&{key}=")?;
            time::write(f, time.clock, span)?;
        }
    }
    Ok(())
}

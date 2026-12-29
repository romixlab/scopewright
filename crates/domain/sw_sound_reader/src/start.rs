//! When a sound file says it was made.

use eventfull_reader_module::api::{DateTime, StartOwned};
use eventfull_reader_module::tables::{NoteLevel, NoteOwned, Place};
use eventfull_time::Tick;
use sw_items::tape::is_date;
use sw_sound_files::Head;
use sw_sound_files::written::Written;
use ww_si::Nanos;

/// The tags that say when a file of `container` was made, the more exact first. The dates in other files are those of a
/// release, and place no recording (FILE-2).
fn tags(container: &str) -> &'static [&'static str] {
    match container {
        "wave" | "rf64" | "w64" => &["origination", "date"],
        "flac" => &["date"],
        _ => &[],
    }
}

/// When the file of `head` says it was made, and what to know of that. A time of a clock nobody set counts as none.
pub(crate) fn start(head: &Head) -> (Option<StartOwned>, Option<NoteOwned>) {
    let mut times = tags(head.container).iter().filter_map(|name| {
        let (_, value) = head.tags.iter().find(|(tag, _)| tag == name)?;
        let written = Written::read(value)?;
        let at = written.since_epoch().filter(is_date)?;
        Some((written, at))
    });
    match times.next() {
        Some((written, at)) => said(written, at),
        None => (None, None),
    }
}

/// The time `written`, which is `at` since the epoch on its own clock or in UTC.
fn said(written: Written, at: Nanos<i64>) -> (Option<StartOwned>, Option<NoteOwned>) {
    let local = |time| StartOwned::Local { date_time: DateTime { day: written.day, time }, zone: None };
    match written.time {
        Some(time) if time.ahead.is_some() => {
            let at = Tick(at.get());
            (Some(StartOwned::Utc { at, known_to: time.known_to }), None)
        }
        Some(time) => (Some(local(time.since_midnight)), None),
        None => {
            let text = "The file says the day it was made and no time: it is placed at midnight.".to_owned();
            let note = NoteOwned { level: NoteLevel::Doubtful, place: Place::All, text };
            (Some(local(Nanos::new(0))), Some(note))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::start;
    use core::num::{NonZeroU16, NonZeroU32};
    use eventfull_reader_module::api::{DateTime, StartOwned};
    use eventfull_sound::SoundShape;
    use eventfull_time::Tick;
    use sw_sound_files::{Encoding, Ends, Head};
    use ww_si::{Days, Nanos};

    /// What a file of `container` with `tags` says.
    fn of(container: &'static str, tags: &[(&str, &str)]) -> (Option<StartOwned>, bool) {
        let head = Head {
            container,
            codec: "pcm_s16le",
            bits: None,
            encoding: Encoding::Int16,
            shape: SoundShape { rate: NonZeroU32::MIN, channels: NonZeroU16::MIN },
            samples: None,
            ends: Ends::Whole,
            tags: tags.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect(),
        };
        let (start, note) = start(&head);
        (start, note.is_some())
    }

    fn local(day: i32, seconds: u64) -> Option<StartOwned> {
        let date_time = DateTime { day: Days::new(day), time: Nanos::new(seconds * 1_000_000_000) };
        Some(StartOwned::Local { date_time, zone: None })
    }

    #[test]
    fn a_zone_makes_a_moment_and_none_is_guessed() {
        let utc = |known_to| {
            Some(StartOwned::Utc {
                at: Tick(1_797_513_900_000_000_000),
                known_to: Nanos::new(known_to),
            })
        };
        assert_eq!(of("flac", &[("date", "2026-12-17T14:25:00+01:00")]), (utc(1_000_000_000), false));
        assert_eq!(of("flac", &[("date", "2026-12-17T13:25:00.000Z")]), (utc(1_000_000), false));
        assert_eq!(of("wave", &[("date", "2026-12-17 13:25:00")]), (local(20_804, 48_300), false));
        assert_eq!(of("wave", &[("date", "2026-12-17")]), (local(20_804, 0), true), "a day alone, and a note");
    }

    #[test]
    fn the_origination_goes_before_a_date() {
        let tags = [("date", "2025-01-01"), ("origination", "2026-12-17 13:25:00")];
        assert_eq!(of("rf64", &tags), (local(20_804, 48_300), false));
        let blank = [("date", "2026-12-17"), ("origination", "           ")];
        assert_eq!(of("wave", &blank), (local(20_804, 0), true));
        let unset = [("date", "2026-12-17"), ("origination", "1970-01-01 00:00:07")];
        assert_eq!(of("wave", &unset), (local(20_804, 0), true), "a clock nobody set");
    }

    #[test]
    fn the_date_of_a_release_is_no_start() {
        assert_eq!(of("mp3", &[("date", "2026-12-17")]), (None, false));
        assert_eq!(of("ogg", &[("date", "2026-12-17T13:25:00Z")]), (None, false));
        assert_eq!(of("flac", &[("date", "1977")]), (None, false));
    }
}

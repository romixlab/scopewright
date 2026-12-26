//! What is asked for: the track, the format, the span, and which kind of data of the track the format takes.

use exact_units::Nanos;
use sw_export::BUILT_IN;
use sw_project_reader::nanos_of_text;
use vc_ui::{Exit, ExitError, Untrusted};

/// The time `text` writes with its unit, for `--from` and `--to`: `2.5s`, `300 ms`.
///
/// # Errors
///
/// Text that is no time with a unit, in words.
pub fn time(text: &str) -> Result<Nanos<i64>, String> {
    nanos_of_text(text).map_err(|error| error.text())
}

/// What is asked for.
pub(super) struct Wanted {
    /// The track's name, as its lane shows it.
    pub(super) track: String,
    /// The format as commands call it, `module/format`.
    pub(super) format: String,
    /// From where to where, counted from the start of the first run that holds the track.
    pub(super) from: Option<Nanos<i64>>,
    pub(super) to: Option<Nanos<i64>>,
}

/// What of a track is written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    /// The samples of a series.
    Series,
    /// The items of a track, a row each.
    Items,
    /// The frames of a CAN bus, as a log of frames.
    Frames,
    /// The levels of a pin.
    Levels,
    /// The levels of a spectrogram.
    Spectrogram,
}

impl Kind {
    /// All of them, the one to take first where a format takes several.
    pub(super) const ALL: [Self; 5] = [Self::Series, Self::Items, Self::Frames, Self::Levels, Self::Spectrogram];

    /// Its name in the command API.
    pub(super) const fn name(self) -> &'static str {
        match self {
            Self::Series => "Series",
            Self::Items => "Items",
            Self::Frames => "Frames",
            Self::Levels => "Levels",
            Self::Spectrogram => "Spectrogram",
        }
    }
}

/// What a track can be written as: of which kind, in which format, and why not where it cannot.
pub(super) struct Offer {
    /// The kind; `None` for one this command does not write.
    pub(super) kind: Option<Kind>,
    /// The format, as commands call it.
    pub(super) format: String,
    /// Why it cannot; `None`: it can.
    pub(super) off: Option<String>,
}

impl Wanted {
    pub(super) fn new(track: &str, format: &str, (from, to): (Option<Nanos<i64>>, Option<Nanos<i64>>)) -> Self {
        let format = if format.contains('/') {
            format.to_owned()
        } else {
            format!("{BUILT_IN}/{format}")
        };
        Self { track: track.to_owned(), format, from, to }
    }

    /// Whether only a span of the track is asked for.
    pub(super) const fn is_span(&self) -> bool {
        self.from.is_some() || self.to.is_some()
    }

    /// The span asked for in nanoseconds of the session, of a track whose first run starts at `start` and whose data ends
    /// before `end`.
    pub(super) fn span(&self, start: i64, end: i64) -> Result<(i64, i64), ExitError> {
        let at = |time: Nanos<i64>| start.saturating_add(time.get());
        let from = self.from.map_or(start, at);
        let to = self.to.map_or_else(|| end.max(from), at);
        if to < from {
            return Err(Exit::BAD_ARGS.error("the span ends before it starts: --to is before --from, or before the track"));
        }
        Ok((from, to))
    }

    /// Which of `offers`, those of the track, is written.
    pub(super) fn kind(&self, offers: &[Offer]) -> Result<Kind, ExitError> {
        let of = |kind: Kind| offers.iter().find(|offer| offer.kind == Some(kind) && offer.format == self.format);
        let all: Vec<(Kind, &Offer)> = Kind::ALL.into_iter().filter_map(|kind| Some((kind, of(kind)?))).collect();
        if let Some((kind, _)) = all.iter().find(|(_, offer)| offer.off.is_none()) {
            return Ok(*kind);
        }
        let mut can: Vec<&str> = offers
            .iter()
            .filter(|offer| offer.kind.is_some() && offer.off.is_none())
            .map(Offer::short)
            .collect();
        can.dedup();
        let can = if can.is_empty() {
            "no format takes it".to_owned()
        } else {
            format!("it goes to {}", listed(can))
        };
        // of several reasons that of the first kind the format is of: the track itself is often of another
        let whys = all.iter().filter_map(|(_, offer)| offer.off.as_deref());
        let why = whys.min_by_key(|why| why.len()).map_or_else(String::new, |why| format!(" {}", Untrusted(why)));
        let (track, format) = (Untrusted(&self.track), Untrusted(short(&self.format)));
        Err(Exit::BAD_ARGS.error(format!("the track {track} does not go to {format}.{why} Of the formats, {can}")))
    }

    /// The error for a format that is none of `known`.
    pub(super) fn no_format(&self, known: impl Iterator<Item = String>) -> ExitError {
        let known: Vec<String> = known.collect();
        let known = listed(known.iter().map(|id| short(id)));
        Exit::BAD_ARGS.error(format!("there is no format {}: the formats are {known}", Untrusted(short(&self.format))))
    }

    /// The lane of `lanes` asked for, each with the name that `name` gives.
    pub(super) fn lane<'l, L>(&self, lanes: &'l [L], name: impl Fn(&'l L) -> &'l str) -> Result<&'l L, ExitError> {
        let mut named = lanes.iter().filter(|lane| name(lane) == self.track);
        let lane = named.next().ok_or_else(|| self.no_track(lanes.iter().map(&name)))?;
        if named.next().is_some() {
            return Err(self.twice());
        }
        Ok(lane)
    }

    /// The error for a track that is none of `known`.
    fn no_track<'k>(&self, known: impl Iterator<Item = &'k str>) -> ExitError {
        Exit::BAD_ARGS.error(format!("there is no track {}: {}", Untrusted(&self.track), tracks(known)))
    }

    /// The error for a name that several lanes have.
    fn twice(&self) -> ExitError {
        let why = format!("several tracks are called {}: rename one in the app", Untrusted(&self.track));
        Exit::BAD_ARGS.error(why)
    }
}

impl Offer {
    fn short(&self) -> &str {
        short(&self.format)
    }
}

/// A format as it is typed: without the app's own module.
pub(super) fn short(format: &str) -> &str {
    format.strip_prefix(BUILT_IN).and_then(|rest| rest.strip_prefix('/')).unwrap_or(format)
}

/// `known` tracks in words.
pub(super) fn tracks<'k>(known: impl Iterator<Item = &'k str>) -> String {
    let mut known = known.peekable();
    if known.peek().is_none() {
        return "the project has none".to_owned();
    }
    format!("the tracks are {}", listed(known))
}

/// `names`, escaped, with commas.
fn listed<'n>(names: impl IntoIterator<Item = &'n str>) -> String {
    let names: Vec<String> = names.into_iter().map(|name| Untrusted(name).to_string()).collect();
    names.join(", ")
}

#[cfg(test)]
mod tests {
    use super::{Kind, Offer, Wanted, time};
    use exact_units::Nanos;

    fn wanted(from: Option<i64>, to: Option<i64>) -> Wanted {
        Wanted::new("ADC", "csv", (from.map(Nanos::new), to.map(Nanos::new)))
    }

    fn offer(kind: Kind, format: &str, off: Option<&str>) -> Offer {
        let format = format!("tech.vhrd.scopewright/{format}");
        Offer { kind: Some(kind), format, off: off.map(str::to_owned) }
    }

    #[test]
    fn a_time_has_its_unit() {
        assert_eq!(time("2.5s"), Ok(Nanos::new(2_500_000_000)));
        assert!(time("2.5").is_err_and(|why| why.contains("unit")));
    }

    #[test]
    fn a_span_counts_from_the_start_of_the_track() {
        assert_eq!(wanted(Some(5), Some(9)).span(100, 200).expect("in order"), (105, 109));
        assert_eq!(wanted(Some(5), None).span(100, 200).expect("in order"), (105, 200));
        assert_eq!(wanted(None, Some(9)).span(100, 200).expect("in order"), (100, 109));
        assert_eq!(wanted(Some(500), None).span(100, 200).expect("in order"), (600, 600), "past the end is empty");
        assert!(wanted(Some(9), Some(5)).span(100, 200).is_err());
    }

    #[test]
    fn the_first_kind_that_the_format_takes_is_written() {
        let offers = [
            offer(Kind::Frames, "csv", None),
            offer(Kind::Series, "csv", Some("No samples.")),
            offer(Kind::Items, "csv", None),
        ];
        assert_eq!(wanted(None, None).kind(&offers).expect("one fits"), Kind::Items);
        let offers = [offer(Kind::Series, "csv", Some("No samples.")), offer(Kind::Items, "json", None)];
        let why = wanted(None, None).kind(&offers).expect_err("none fits").to_string();
        assert!(why.contains("No samples.") && why.contains("it goes to json"), "{why}");
    }
}

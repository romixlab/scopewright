//! "Make a table" of a selection's menu (DATA-7): the events or the samples of the span, a histogram or a spectrum of it, as a
//! table of the project. The call is `data.derive`, which an agent has too.

use crate::analysis_calls::{Call, Done};
use crate::lane_entries::plain;
use eventfull_timeline::widget::LaneAction;
use sw_api::Caller;
use sw_api::sw_analyses_api::SpectrogramSettings;
use sw_api::sw_data_api::{Data as _, DeriveWhatOwned, NewDerivedOwned};
use sw_api_types::ww_si::Count;
use sw_api_types::ww_si::units::Item;
use sw_api_types::{TimeRange, TrackId, TrackRef};
use sw_capture::Captures;
use sw_capture::eventfull_store::Store;
use sw_commands::Commands;
use sw_jobs::Offer;
use sw_jobs::offers::{NO_RUN, covers};
use ww_api::prelude::MaxLen;

/// The submenu.
const MAKE: &str = "Make a table";
/// What the id of its entries starts with; the track's number, `/` and the kind follow.
const PREFIX: &str = "table/";
/// The bins of a histogram made from the menu; a call names its own.
const BINS: Count<Item, u32> = Count::new(100);

/// What a table is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Events,
    Samples,
    Histogram,
    Spectrum,
}

impl Kind {
    const ALL: [Self; 4] = [Self::Events, Self::Samples, Self::Histogram, Self::Spectrum];

    /// Its part of an entry's id, and of the table's name.
    const fn key(self) -> &'static str {
        match self {
            Self::Events => "events",
            Self::Samples => "samples",
            Self::Histogram => "histogram",
            Self::Spectrum => "spectrum",
        }
    }

    const fn label(self) -> &'static str {
        match self {
            Self::Events => "Events",
            Self::Samples => "Samples",
            Self::Histogram => "Histogram",
            Self::Spectrum => "Spectrum",
        }
    }

    const fn hover(self) -> &'static str {
        match self {
            Self::Events => "A row per event of the selected span, with its time and a column per field",
            Self::Samples => "A row per sample of the selected span, with its time and a column per channel",
            Self::Histogram => "A row per bin: how many samples of the selected span lie in it",
            Self::Spectrum => "A row per frequency of the selected span, as the Spectrum view computes it at first",
        }
    }

    /// The track it reads, where `track` holds what it is made of.
    fn input(self, store: &Store, track: TrackId) -> Option<TrackRef> {
        match self {
            Self::Events => sw_jobs::rate::events_of(store, track),
            Self::Samples | Self::Histogram | Self::Spectrum => sw_jobs::series::series_of(store, track),
        }
    }

    fn what(self) -> DeriveWhatOwned {
        let spectrum = SpectrogramSettings::DEFAULT;
        match self {
            Self::Events => DeriveWhatOwned::Events { fields: MaxLen::default() },
            Self::Samples => DeriveWhatOwned::Samples,
            Self::Histogram => DeriveWhatOwned::Histogram { field: None, bins: BINS },
            Self::Spectrum => DeriveWhatOwned::Spectrum { size: spectrum.fft, window: spectrum.window },
        }
    }
}

/// The entries of a selection's menu over `span`: per track of `named`, with the name its submenu takes, the tables it can
/// become. The entries of one track sit in the submenu itself. One whose span holds no run of its track is off.
pub(crate) fn offers(captures: &Captures, span: TimeRange, named: &[(TrackId, String)]) -> Vec<LaneAction> {
    let mut entries = Vec::new();
    for (track, name) in named {
        let mut menu = vec![MAKE.to_owned()];
        if named.len() > 1 {
            menu.push(name.clone());
        }
        let off = (!covers(captures, *track, span)).then(|| NO_RUN.to_owned());
        let kinds = Kind::ALL.into_iter().filter(|kind| kind.input(captures.store(), *track).is_some());
        entries.extend(kinds.map(|kind| {
            plain(Offer {
                id: id_of(*track, kind),
                label: kind.label().to_owned(),
                hover: kind.hover().to_owned(),
                off: off.clone(),
                menu: menu.clone(),
                checked: None,
            })
        }));
    }
    entries
}

fn id_of(track: TrackId, kind: Kind) -> String {
    format!("{PREFIX}{}/{}", track.0, kind.key())
}

/// The track and the kind an entry's `id` names; `None` for another entry's id.
fn read_id(id: &str) -> Option<(TrackId, Kind)> {
    let (track, key) = id.strip_prefix(PREFIX)?.split_once('/')?;
    let kind = Kind::ALL.into_iter().find(|kind| kind.key() == key)?;
    Some((TrackId(track.parse().ok()?), kind))
}

/// The track of entry `id` and the call that makes its table over `span`, said in words; `None` for another entry's id. No call
/// where the track no longer holds what the table is made of, or every name for it is in use.
pub(crate) fn chosen(commands: &Commands, api: Caller, (id, span): (&str, Option<TimeRange>)) -> Option<(TrackId, Option<(String, Call)>)> {
    let (track, kind) = read_id(id)?;
    let captures = commands.captures();
    let new = || {
        let name = format!("{} {}", sw_linked_ui::names::lane_name(&captures, track), kind.key());
        Some(NewDerivedOwned {
            path: commands.free_table_path(&name)?,
            track: kind.input(captures.store(), track)?,
            range: Some(span?),
            what: kind.what(),
            note: MaxLen::default(),
            replace: false,
        })
    };
    let call = |new| -> (String, Call) { (MAKE.to_owned(), Box::pin(made(api, new))) };
    Some((track, new().map(call)))
}

async fn made(api: Caller, new: NewDerivedOwned) -> Done {
    let path = new.path.0.to_string();
    let result = api.data().derive(&api.cx(), new).await;
    Done::Table {
        path,
        result: result.map(drop).map_err(|error| format!("{MAKE} failed: {error}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{Kind, id_of, read_id};
    use sw_api_types::TrackId;

    #[test]
    fn an_entry_names_its_track_and_its_kind_and_no_other_entry_does() {
        for kind in Kind::ALL {
            assert_eq!(read_id(&id_of(TrackId(7), kind)), Some((TrackId(7), kind)));
        }
        for id in ["span/7/rate", "table/7", "table/7/", "table/x/samples", "table/7/rows", ""] {
            assert_eq!(read_id(id), None, "{id}");
        }
    }
}

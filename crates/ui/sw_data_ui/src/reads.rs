//! What the page reads: the entries of a place, page after page, and one entry in full.

use crate::acts::Act;
use crate::finder::{Look, Place};
use crate::picks::Picks;
use crate::settings;
use std::pin::Pin;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_api::sw_data_api::{
    COLUMNS_PAGE_MAX, ColumnInfoOwned, Data as _, EntryDetailOwned, EntryInfoOwned, EntryPageOwned, EntryQueryOwned, EntrySort, OldItems,
    PlaceInfoOwned, VERSIONS_PAGE_MAX, VersionInfoOwned,
};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Entry;

/// A page of entries on its way.
pub type Reading = Pin<Box<dyn Future<Output = Result<EntryPageOwned, Failed>> + Send>>;

/// How a page of entries is asked for: `data.list` of the caller, or made answers in a test.
pub type ReadEntries = Arc<dyn Fn(Caller, EntryQueryOwned, Option<DataPathOwned>) -> Reading + Send + Sync>;

/// `data.list`.
pub(crate) fn listed() -> ReadEntries {
    Arc::new(|api, query, after| Box::pin(async move { Ok(api.data().list(&api.cx(), query, after).await?) }))
}

/// The entries of a place, as last read.
#[derive(Debug)]
pub(crate) struct Shown {
    /// Where they are kept.
    pub(crate) place: Place,
    pub(crate) entries: Vec<EntryInfoOwned>,
    /// How many more there are.
    pub(crate) left_out: Count<Entry, u64>,
    /// What the settings among them say.
    pub(crate) settings: settings::Said,
    /// What the project keeps in the way of an older version, and does not use.
    pub(crate) old: OldItems,
}

impl Shown {
    /// The entries that `picks` has, in the order of the list.
    pub(crate) fn picked(&self, picks: &Picks) -> Vec<&EntryInfoOwned> {
        self.entries.iter().filter(|entry| picks.has(entry.path.0.as_str())).collect()
    }

    /// Why `act` is off for the entry at `path`, together with those that `picks` has where it is one of them.
    pub(crate) fn off(&self, act: Act, path: &DataPathOwned, picks: &Picks) -> Option<&'static str> {
        let entries = if picks.has(path.0.as_str()) {
            self.picked(picks)
        } else {
            self.entries.iter().filter(|entry| entry.path == *path).collect()
        };
        act.off_for_all(&entries, &self.place)
    }
}

/// Every place there is.
pub(crate) async fn places(api: Caller) -> Result<Vec<PlaceInfoOwned>, Failed> {
    Ok(api.data().places(&api.cx()).await?.into_inner())
}

/// What is asked for.
#[derive(Debug, Clone)]
pub(crate) struct ListAsked {
    pub(crate) place: Place,
    pub(crate) order: EntrySort,
    pub(crate) text: String,
    /// Most entries read.
    pub(crate) entries_max: usize,
}

impl ListAsked {
    pub(crate) fn of(look: &Look, text: &str, entries_max: usize) -> Self {
        Self {
            place: look.place.clone(),
            order: look.order.asked(),
            text: text.trim().to_owned(),
            entries_max,
        }
    }

    fn query(&self) -> Result<EntryQueryOwned, Failed> {
        let text = (!self.text.is_empty()).then(|| MaxLen::new(self.text.clone())).transpose();
        Ok(EntryQueryOwned {
            place: self.place.asked(),
            under: None,
            kind: None,
            text: text.map_err(|error| Failed::new(format!("the text to find is too long: {error}")))?,
            sort: self.order,
        })
    }
}

/// Reads what is `asked` through `read_entries`, page after page.
pub(crate) async fn read(api: Caller, read_entries: ReadEntries, asked: ListAsked) -> Result<Shown, Failed> {
    let settings = match asked.place {
        Place::Project => settings::read(&api).await?,
        Place::Pc | Place::Attached(_) => settings::Said::default(),
    };
    let mut shown = Shown {
        place: asked.place.clone(),
        entries: Vec::new(),
        left_out: Count::new(0),
        settings,
        old: OldItems::default(),
    };
    let mut after: Option<DataPathOwned> = None;
    loop {
        let EntryPageOwned { entries, left_out, next, old } = read_entries(api.clone(), asked.query()?, after).await?;
        shown.entries.extend(entries.into_inner());
        (shown.left_out, shown.old) = (left_out, old);
        after = next;
        if after.is_none() || shown.entries.len() >= asked.entries_max {
            break;
        }
    }
    Ok(shown)
}

/// One entry in full.
#[derive(Debug, Clone)]
pub struct Detail {
    /// What is said of it.
    pub entry: EntryDetailOwned,
    /// Its columns, from the first to the last one asked for.
    pub columns: Vec<ColumnInfoOwned>,
    /// Its versions, the newest first; none for an entry of another place than the project.
    pub versions: Vec<VersionInfoOwned>,
    /// How many older ones there are.
    pub versions_left: Count<Entry, u64>,
}

/// An entry on its way.
pub type ReadingDetail = Pin<Box<dyn Future<Output = Result<Detail, Failed>> + Send>>;

/// How an entry is asked for: `data.describe` and `data.versions` of the caller, or a made answer in a test.
pub type ReadDetail = Arc<dyn Fn(Caller, DetailAsked) -> ReadingDetail + Send + Sync>;

/// The entry asked for, and how much of it.
#[derive(Debug, Clone)]
pub struct DetailAsked {
    /// The place that keeps it.
    pub place: DataPlaceOwned,
    /// Its path there.
    pub path: DataPathOwned,
    columns_max: usize,
    versions_max: usize,
}

impl DetailAsked {
    pub(crate) fn new(place: DataPlaceOwned, path: DataPathOwned) -> Self {
        Self {
            place,
            path,
            columns_max: COLUMNS_PAGE_MAX,
            versions_max: VERSIONS_PAGE_MAX,
        }
    }

    pub(crate) fn more_columns(&mut self) {
        self.columns_max = self.columns_max.saturating_add(COLUMNS_PAGE_MAX);
    }

    pub(crate) fn more_versions(&mut self) {
        self.versions_max = self.versions_max.saturating_add(VERSIONS_PAGE_MAX);
    }
}

/// `data.describe` and `data.versions`, page after page.
pub(crate) fn described() -> ReadDetail {
    Arc::new(|api, asked| Box::pin(describe(api, asked)))
}

async fn describe(api: Caller, asked: DetailAsked) -> Result<Detail, Failed> {
    let at = DataRefOwned { place: asked.place.clone(), path: asked.path.clone() };
    let mut entry = api.data().describe(&api.cx(), at.clone(), None).await?;
    let mut columns = entry.columns.to_vec();
    while let Some(from) = entry.next.filter(|_| columns.len() < asked.columns_max) {
        let page = api.data().describe(&api.cx(), at.clone(), Some(from)).await?;
        columns.extend(page.columns.iter().cloned());
        (entry.next, entry.left_out) = (page.next, page.left_out);
    }
    if asked.place != DataPlaceOwned::Project {
        return Ok(Detail {
            entry,
            columns,
            versions: Vec::new(),
            versions_left: Count::new(0),
        });
    }
    let page = api.data().versions(&api.cx(), asked.path.clone(), None).await?;
    let (mut versions, mut next, mut versions_left) = (page.versions.into_inner(), page.next, page.left_out);
    while let Some(before) = next.filter(|_| versions.len() < asked.versions_max) {
        let page = api.data().versions(&api.cx(), asked.path.clone(), Some(before)).await?;
        versions.extend(page.versions.into_inner());
        (next, versions_left) = (page.next, page.left_out);
    }
    Ok(Detail { entry, columns, versions, versions_left })
}

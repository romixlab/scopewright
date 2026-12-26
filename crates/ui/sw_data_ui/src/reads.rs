//! What the page reads: the entries of a place, page after page.

use crate::finder::{Look, Place};
use std::pin::Pin;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::DataPathOwned;
use sw_api::sw_data_api::{Data as _, EntryInfoOwned, EntryPageOwned, EntryQueryOwned, EntrySort};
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
    pub(crate) entries: Vec<EntryInfoOwned>,
    /// How many more there are.
    pub(crate) left_out: Count<Entry, u64>,
}

/// What is asked for.
#[derive(Debug, Clone)]
pub(crate) struct Asked {
    pub(crate) place: Place,
    pub(crate) order: EntrySort,
    pub(crate) text: String,
    /// Most entries read.
    pub(crate) entries_max: usize,
}

impl Asked {
    pub(crate) fn of(look: &Look, text: &str, entries_max: usize) -> Self {
        Self {
            place: look.place,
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
pub(crate) async fn read(api: Caller, read_entries: ReadEntries, asked: Asked) -> Result<Shown, Failed> {
    let mut shown = Shown { entries: Vec::new(), left_out: Count::new(0) };
    let mut after: Option<DataPathOwned> = None;
    loop {
        let EntryPageOwned { entries, left_out, next, .. } = read_entries(api.clone(), asked.query()?, after).await?;
        shown.entries.extend(entries.into_inner());
        shown.left_out = left_out;
        after = next;
        if after.is_none() || shown.entries.len() >= asked.entries_max {
            break;
        }
    }
    Ok(shown)
}

//! What the page reads: the entries of a place, page after page, and the scripts of the project.

use crate::finder::{Look, Place};
use std::pin::Pin;
use std::sync::Arc;
use sw_api::Caller;
use sw_api::sw_api_types::{ActorId, DataPathOwned, DataRoot};
use sw_api::sw_data_api::{
    Data as _, EntryInfoOwned, EntryKindOwned, EntryPageOwned, EntryQueryOwned, EntrySort, EntryStateOwned, WallTime,
};
use sw_api::sw_script_api::{ScriptInfoOwned, Scripts as _};
use sw_panels::Failed;
use ww_api::prelude::MaxLen;
use ww_si::units::Entry;
use ww_si::{Bytes, Count, Nanos};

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
    if asked.place == Place::Project {
        let scripts = api.scripts().list(&api.cx()).await?.into_inner();
        add_scripts(&mut shown.entries, &scripts, &asked.text);
    }
    Ok(shown)
}

/// Adds those of `scripts` that `data.list` did not name and whose name holds `text`.
// TODO(DATA-1): data.list names the scripts too once it reads the project's entries.
fn add_scripts(entries: &mut Vec<EntryInfoOwned>, scripts: &[ScriptInfoOwned], text: &str) {
    let text = text.to_lowercase();
    let is_listed = |info: &ScriptInfoOwned, entries: &[EntryInfoOwned]| {
        let is_it = |entry: &EntryInfoOwned| matches!(entry.kind, EntryKindOwned::Script { script, .. } if script == info.script);
        entries.iter().any(is_it)
    };
    for info in scripts {
        if !info.name.to_lowercase().contains(&text) || is_listed(info, entries) {
            continue;
        }
        // a script's name is far shorter than a path may be
        let Ok(path) = MaxLen::new(format!("{}{}", DataRoot::Scripts.prefix(), info.name.as_str())) else {
            continue;
        };
        entries.push(EntryInfoOwned {
            path: DataPathOwned(path),
            kind: EntryKindOwned::Script {
                script: info.script,
                used_as: info.used_as,
                revision: info.revision,
            },
            size: Bytes::new(0),
            state: EntryStateOwned::Whole,
            is_stale: false,
            is_from_outside: info.changed_by.is_none(),
            by: info.changed_by.unwrap_or(ActorId(0)),
            by_name: None,
            changed: WallTime::new(Nanos::new(0)),
        });
    }
}

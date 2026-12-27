//! "On this PC" under the saved transactions: the list the library keeps for the bus beside every project, from before
//! a project held one (I2C-4). It is a file, so the web build has none.

use crate::bus::TileBus;
use crate::calls::source;
use crate::line::OneLine;
use crate::named;
use crate::saved::{Removed, load_button, missing, no_room, undo_button};
use egui::{Button, Context, Ui, WidgetType};
use sw_api::Caller;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_library_api::{I2cListOwned, I2cTransactionOwned};
use sw_i2c::bench::TRANSACTIONS_MAX;
use sw_panels::{Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::{Tip, Tone, UiExt as _, props};
use ww_api::prelude::MaxLen;

/// Why there is no list on this PC; `None` where there is one.
const NO_FILES: Option<&str> = if cfg!(target_arch = "wasm32") {
    Some("Lists on this PC are files, which the app in a browser has none of")
} else {
    None
};

/// The list as read or as saved, or why not.
type Came = Result<Vec<I2cTransactionOwned>, String>;

/// What the tile keeps between frames for it.
#[derive(Default)]
pub(crate) struct OnPc {
    /// The read of the list and its saves; made in the first frame.
    feed: Option<Feed<Came, Failed, Changes>>,
    /// The list; `None` until it was read.
    list: Option<Vec<I2cTransactionOwned>>,
    removed: Option<Removed>,
    /// What Undo remove had before the last change, for when that is not saved.
    before: Option<Removed>,
    /// Why it was not read, or its last change not saved.
    failed: Option<String>,
}

/// What a person asked of the list.
enum Ask {
    /// To add these to the project's list.
    Bring(Vec<I2cTransactionOwned>),
    /// To save this list on this PC.
    Save(Vec<I2cTransactionOwned>),
    Remove(usize),
    UndoRemove,
}

impl OnPc {
    /// Whether there is anything of it to show: a transaction, one to put back, or why there is none.
    pub(crate) fn has_something(&self) -> bool {
        self.failed.is_some() || self.removed.is_some() || self.list.as_ref().is_some_and(|list| !list.is_empty())
    }

    /// Draws it. A click puts a transaction into `line`, without sending it.
    pub(crate) fn ui(&mut self, ui: &mut Ui, bus: &mut TileBus, line: &mut OneLine) {
        let about = "The list kept on this PC for this bus, beside every project";
        Tip::new("On this PC").text(about).show(ui.strong("On this PC"));
        if let Some(why) = &self.failed {
            props::notice(ui, Tone::Crit, format!("The list on this PC: {why}"));
        }
        let project = bus.file().map(|file| file.transactions.clone());
        let mut asked = self.bar(ui, project.as_deref());
        let why = self.why_not();
        for (transaction, at) in self.list.iter().flatten().zip(0usize..) {
            ui.horizontal_wrapped(|ui| {
                if !transaction.name.is_empty() {
                    Tip::new("Name").text("What the transaction is called").show(ui.label(transaction.name.as_str()));
                }
                if load_button(ui, transaction, &format!("On this PC {}", at + 1)) {
                    line.put(transaction);
                }
                // spirit-level: allow(ui-destructive-unconfirmed) Undo remove above the list puts it back
                let remove = ui.add_enabled(why.is_none(), Button::new("Remove"));
                named::name(&remove, WidgetType::Button, &format!("Remove {} from this PC", at + 1));
                let about = "Takes it out of the list on this PC; Undo remove puts it back";
                if Tip::new("Remove").text(about).off_because(why).show(remove).clicked() {
                    asked = Some(Ask::Remove(at));
                }
            });
        }
        if self.list.as_ref().is_some_and(Vec::is_empty) {
            ui.muted_label("Nothing is kept on this PC for this bus.");
        }
        if let Some(asked) = asked {
            self.done(asked, bus);
        }
    }

    /// Why the list cannot be changed now; `None` when it can.
    fn why_not(&self) -> Option<&'static str> {
        let is_saving = self.feed.as_ref().is_some_and(|feed| feed.commands_waiting() > 0);
        NO_FILES
            .or_else(|| self.list.is_none().then_some("The list on this PC is not read"))
            .or_else(|| is_saving.then_some("The last change is still being saved"))
    }

    /// Bring into the project, Keep on this PC and Undo remove, with the list of the `project`.
    fn bar(&self, ui: &mut Ui, project: Option<&[I2cTransactionOwned]>) -> Option<Ask> {
        let here = self.list.as_deref().unwrap_or_default();
        let why_not = self.why_not();
        let mut asked = None;
        ui.horizontal_wrapped(|ui| {
            let lacks = missing(here, project.unwrap_or_default());
            let why = why_not.map(str::to_owned).or_else(|| match project {
                None => Some("The bus's file is not read".to_owned()),
                Some(_) if here.is_empty() => Some("The list on this PC is empty".to_owned()),
                Some(_) if lacks.is_empty() => Some("The project has all of them".to_owned()),
                Some(project) => no_room(project.len(), lacks.len()),
            });
            let bring = ui.add_enabled(why.is_none(), Button::new("Bring into the project"));
            let about = "Adds the transactions below to the project's list; they stay on this PC too";
            if Tip::new("Bring into the project").text(about).off_because(why).show(bring).clicked() {
                asked = Some(Ask::Bring(lacks));
            }
            let lacks = missing(project.unwrap_or_default(), here);
            let why = why_not.map(str::to_owned).or_else(|| match lacks.len() {
                0 => Some("The project has no transaction that is not on this PC".to_owned()),
                more => no_room(here.len(), more),
            });
            let keep = ui.add_enabled(why.is_none(), Button::new("Keep on this PC"));
            let about = "Adds the project's list to the one on this PC, for other projects";
            if Tip::new("Keep on this PC").text(about).off_because(why).show(keep).clicked() {
                asked = Some(Ask::Save([here, lacks.as_slice()].concat()));
            }
            let full = (here.len() >= TRANSACTIONS_MAX).then_some(crate::saved::FULL);
            if self.removed.is_some() && undo_button(ui, self.removed.as_ref(), "Undo remove on this PC", why_not.or(full)) {
                asked = Some(Ask::UndoRemove);
            }
        });
        asked
    }

    fn done(&mut self, asked: Ask, bus: &mut TileBus) {
        let mut list = self.list.clone().unwrap_or_default();
        let before = self.removed.clone();
        match asked {
            Ask::Bring(lacks) => {
                if let Err(why) = bus.change_file(|file| file.transactions.extend(lacks)) {
                    self.failed = Some(why.to_string());
                }
                return;
            }
            Ask::Save(whole) => list = whole,
            Ask::Remove(at) => self.removed = Removed::take(&mut list, at).or(self.removed.take()),
            Ask::UndoRemove => {
                if let Some(removed) = self.removed.take() {
                    removed.put_back(&mut list);
                }
            }
        }
        self.before = before;
        self.save(list, bus);
    }

    /// Reads the list in the first frame, and takes what a save came to.
    pub(crate) fn follow(&mut self, ctx: &Context, bus: &TileBus) {
        if NO_FILES.is_some() {
            return;
        }
        let source = match source(bus.bus().role(), bus.bus().path()) {
            Ok(source) => source,
            Err(why) => {
                self.failed = Some(why);
                return;
            }
        };
        let api = bus.api();
        // no change of the session tells of the library's lists
        let feed = self.feed.get_or_insert_with(|| sw_panels::following(api.clone(), |_change| false));
        let look = || {
            let load = move |api| sw_panels::answered(read(api, source.clone()));
            sw_panels::run(api, Spec::read("i2c.on_pc"), load)
        };
        for came in feed.poll(ctx, look) {
            match came {
                Ok(Ok(list)) => (self.list, self.failed) = (Some(list), None),
                Ok(Err(why)) => (self.failed, self.removed) = (Some(why), self.before.take()),
                Err(failure) => (self.failed, self.removed) = (Some(failure.to_string()), self.before.take()),
            }
        }
    }

    fn save(&mut self, list: Vec<I2cTransactionOwned>, bus: &TileBus) {
        let source = source(bus.bus().role(), bus.bus().path());
        let sent = source.and_then(|source| {
            let feed = self.feed.as_mut().ok_or_else(|| "the list is not read".to_owned())?;
            let save = |api| sw_panels::answered(save(api, source, list));
            feed.send(|| sw_panels::spawn(bus.api(), "i2c.on_pc.save", save)).map_err(|full| full.to_string())
        });
        if let Err(why) = sent {
            (self.failed, self.removed) = (Some(why), self.before.take());
        }
    }
}

/// The list the library keeps for `source`.
async fn read(api: Caller, source: SourceRefOwned) -> Came {
    let list = api.library().i2c_list(&api.cx(), source).await.map_err(|e| e.to_string())?;
    Ok(list.transactions.into_inner())
}

/// Saves `list` for `source`, over the one there.
async fn save(api: Caller, source: SourceRefOwned, list: Vec<I2cTransactionOwned>) -> Came {
    let transactions = MaxLen::new(list.clone()).map_err(|e| format!("not saved: {e}"))?;
    let saved = api.library().save_i2c_list(&api.cx(), source, I2cListOwned { transactions }).await;
    saved.map(|()| list).map_err(|e| format!("not saved: {e}"))
}

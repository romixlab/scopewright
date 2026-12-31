//! What is known of the entry picked, as last read: conditions, columns, origin, versions and note (DATA-1).
//!
//! What the columns hold is read from the cells, so a pick is asked for only once it rests: walking the list with the arrows
//! reads nothing on the way.

mod draw;

pub(crate) use draw::when;

use crate::reads::{Detail, DetailAsked, ReadDetail};
use egui::{Context, Ui};
use std::sync::Arc;
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, EntryRef, TimeRange};
use sw_api::sw_data_api::{ColumnInfoOwned, Data as _, EntryInfoOwned, EntryKindOwned, NewDerivedOwned};
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_theme::Tone;
use ww_si::Millis;

/// How long a pick rests before it is read.
const RESTS: Millis<u32> = Millis::new(120);
/// How long after a read that failed it is read again.
const RETRY: Millis<u32> = Millis::new(3_000);

/// Why a request was not sent.
const TOO_MANY: &str = "Too many requests wait: try again once they are answered";

/// What the feed of an entry brings.
enum Came {
    Read(Detail),
    WentBack,
    /// A job makes the table once more.
    Making,
}

/// What makes the table at a path of the project once more; `None` for one that was not made from a track.
pub type AskedAgain = Arc<dyn Fn(&DataPathOwned) -> Option<NewDerivedOwned> + Send + Sync>;

/// The entry picked and what was read of it.
pub(crate) struct Inspector {
    api: Api,
    read_detail: ReadDetail,
    asked: Option<DetailAsked>,
    /// When it was picked, on the window's clock; `None` once it was asked for.
    picked_at: Option<Millis<u64>>,
    feed: Option<Feed<Came, Failed, Changes>>,
    shown: Option<Detail>,
    failed: Option<String>,
    /// Why the last way back did not work.
    refused: Option<String>,
    again: Option<AskedAgain>,
    /// The table is being made once more.
    is_making: bool,
    /// Transient: the span to show on the timeline.
    span: Option<TimeRange>,
    /// The entry whose recipe is to open, until the page takes it.
    recipe: Option<DataPathOwned>,
    /// Something failed here since the page asked last, for a person who may have it out of sight.
    is_needed: bool,
}

impl Inspector {
    pub(crate) fn new(api: Api, read_detail: ReadDetail) -> Self {
        Self {
            api,
            read_detail,
            asked: None,
            picked_at: None,
            feed: None,
            shown: None,
            failed: None,
            refused: None,
            again: None,
            is_making: false,
            span: None,
            recipe: None,
            is_needed: false,
        }
    }

    /// Whether the entry did not read, or a command failed, since the last call.
    pub(crate) fn take_need(&mut self) -> bool {
        core::mem::take(&mut self.is_needed)
    }

    /// The same, which makes a table once more as `again` tells.
    pub(crate) fn making_again(self, again: AskedAgain) -> Self {
        Self { again: Some(again), ..self }
    }

    /// The span whose button was clicked since the last call.
    pub(crate) fn take_span(&mut self) -> Option<TimeRange> {
        self.span.take()
    }

    /// Takes `picked` of `place` as the entry to tell of, and what was read of it since the last frame.
    pub(crate) fn poll(&mut self, ctx: &Context, picked: Option<(&EntryInfoOwned, &DataPlaceOwned)>) {
        let at = picked.filter(|(entry, _)| is_told(entry)).map(|(entry, place)| (place, &entry.path));
        if self.asked.as_ref().map(|asked| (&asked.place, &asked.path)) != at {
            self.asked = at.map(|(place, path)| DetailAsked::new(place.clone(), path.clone()));
            self.picked_at = Some(sw_panels::window_time(ctx));
            (self.feed, self.shown, self.failed, self.refused) = (None, None, None, None);
            (self.is_making, self.is_needed) = (false, false);
        }
        let Some(asked) = &self.asked else { return };
        if let Some(at) = self.picked_at {
            let rested = sw_panels::window_time(ctx).saturating_sub(at);
            let left = u64::from(RESTS.get()).saturating_sub(rested.get());
            if left > 0 {
                return ctx.request_repaint_after(core::time::Duration::from_millis(left));
            }
            self.picked_at = None;
        }
        let api = &self.api;
        let feed = self
            .feed
            .get_or_insert_with(|| sw_panels::following(api.clone(), |kind| matches!(kind, ChangeKind::Data)));
        let read = || {
            let (read_detail, asked) = (self.read_detail.clone(), asked.clone());
            sw_panels::run(api, Spec::read("data.describe"), move |caller| {
                let reading = read_detail(caller, asked.clone());
                async move { reading.await.map(Came::Read) }
            })
        };
        for came in feed.poll(ctx, read) {
            match came {
                Ok(Came::Read(detail)) => {
                    // a job that failed leaves it stale: it can be asked for again once another entry was picked
                    self.is_making &= detail.entry.stale.is_some();
                    (self.shown, self.failed) = (Some(detail), None);
                }
                Ok(Came::WentBack) => self.refused = None,
                Ok(Came::Making) => (self.refused, self.is_making) = (None, true),
                Err(error) => (self.refused, self.is_needed) = (Some(error.to_string()), true),
            }
        }
        if let Some(why) = sw_panels::failed_read(feed, ctx, RETRY) {
            // said once: it is read again and again, and the person may have closed the panel since
            self.is_needed |= self.failed.is_none();
            self.failed = Some(why);
        }
    }

    /// The columns of the table at `path` of the project as far as they are read; `None` for one that is not picked.
    pub(crate) fn columns_of(&self, path: &DataPathOwned) -> Option<&[ColumnInfoOwned]> {
        let asked = self.asked.as_ref()?;
        let is_it = asked.place == DataPlaceOwned::Project && asked.path == *path;
        self.shown.as_ref().filter(|_| is_it).map(|shown| shown.columns.as_slice())
    }

    /// The note of the entry picked, once it is read.
    pub(crate) fn note(&self) -> Option<&str> {
        self.shown.as_ref().map(|shown| shown.entry.note.as_str())
    }

    /// The entry of the project whose recipe was asked for since the last call.
    pub(crate) fn take_recipe(&mut self) -> Option<DataPathOwned> {
        self.recipe.take()
    }

    /// Draws what is known of `picked` under its headings.
    pub(crate) fn ui(&mut self, ui: &mut Ui, picked: Option<&EntryInfoOwned>) {
        for why in [&self.failed, &self.refused].into_iter().flatten() {
            ve_theme::props::notice(ui, Tone::Crit, sw_panels::shown(why));
        }
        let known = match (picked, &self.shown) {
            (None, _) => draw::Known::NothingPicked,
            (Some(entry), _) if !is_told(entry) => draw::Known::Kind(entry),
            (Some(_), Some(detail)) => draw::Known::Detail(detail, self.ways()),
            (Some(_), None) => draw::Known::Reading,
        };
        let did = draw::ui(ui, &known);
        self.follow(ui, did);
    }

    /// Does what was clicked.
    fn follow(&mut self, ui: &Ui, did: Option<draw::Did>) {
        match did {
            Some(draw::Did::MoreColumns) => self.ask(ui.ctx(), DetailAsked::more_columns),
            Some(draw::Did::MoreVersions) => self.ask(ui.ctx(), DetailAsked::more_versions),
            Some(draw::Did::GoBack(version)) => self.go_back(version),
            Some(draw::Did::Show(range)) => self.span = Some(range),
            Some(draw::Did::MakeAgain) => self.make_again(),
            Some(draw::Did::OpenRecipe) => {
                let here = self.asked.as_ref().filter(|asked| asked.place == DataPlaceOwned::Project);
                self.recipe = here.map(|asked| asked.path.clone());
            }
            None => {}
        }
    }

    /// What can be done with where the entry came from.
    fn ways(&self) -> draw::Ways {
        let is_own = self.asked.as_ref().is_some_and(|asked| asked.place == DataPlaceOwned::Project);
        match (is_own, self.is_making) {
            (false, _) => draw::Ways::None,
            (true, true) => draw::Ways::Making,
            (true, false) => draw::Ways::All,
        }
    }

    /// Makes the table picked once more from what its track holds now, with the note it has; the old one stays as a version.
    fn make_again(&mut self) {
        let (Some(asked), Some(feed)) = (&self.asked, &mut self.feed) else {
            return;
        };
        let Some(new) = self.again.as_ref().and_then(|again| again(&asked.path)) else {
            self.refused = Some("The table does not say what it was made from, in a way that this version reads".to_owned());
            return;
        };
        let note = self.shown.as_ref().map(|shown| shown.entry.note.clone()).unwrap_or_default();
        let new = NewDerivedOwned { note, ..new };
        let make = move |caller: sw_api::Caller| {
            let new = new.clone();
            async move {
                caller.data().derive(&caller.cx(), new).await?;
                Ok(Came::Making)
            }
        };
        if feed.send(|| sw_panels::run(&self.api, Spec::command("data.derive"), make)).is_err() {
            self.refused = Some(TOO_MANY.to_owned());
        }
    }

    /// Reads again with what `more` made of what is asked for; what is shown stays until then.
    fn ask(&mut self, ctx: &Context, more: fn(&mut DetailAsked)) {
        if let Some(asked) = &mut self.asked {
            more(asked);
        }
        if let Some(feed) = &mut self.feed {
            feed.read_within(ctx, core::time::Duration::ZERO);
        }
    }

    fn go_back(&mut self, version: EntryRef) {
        let (Some(asked), Some(feed)) = (&self.asked, &mut self.feed) else {
            return;
        };
        let (api, path): (_, DataPathOwned) = (&self.api, asked.path.clone());
        let go = move |caller: sw_api::Caller| {
            let path = path.clone();
            async move {
                caller.data().go_back(&caller.cx(), path, version).await?;
                Ok(Came::WentBack)
            }
        };
        if feed.send(|| sw_panels::run(api, Spec::command("data.go_back"), go)).is_err() {
            self.refused = Some(TOO_MANY.to_owned());
        }
    }
}

/// Whether the project tells more of `entry` than the list does.
fn is_told(entry: &EntryInfoOwned) -> bool {
    matches!(entry.kind, EntryKindOwned::Table { .. } | EntryKindOwned::Grid { .. } | EntryKindOwned::File { .. })
}

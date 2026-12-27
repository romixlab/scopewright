//! What is known of the entry picked, as last read: conditions, columns, origin, versions and note (DATA-1).
//!
//! What the columns hold is read from the cells, so a pick is asked for only once it rests: walking the list with the arrows
//! reads nothing on the way.

mod draw;

pub(crate) use draw::when;

use crate::reads::{Detail, DetailAsked, ReadDetail};
use egui::{Context, Ui};
use sw_api::sw_api_types::{DataPathOwned, DataPlaceOwned, EntryRef};
use sw_api::sw_data_api::{Data as _, EntryInfoOwned, EntryKindOwned};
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

/// What the feed of an entry brings.
enum Came {
    Read(Detail),
    WentBack,
}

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
    /// The entry whose recipe is to open, until the page takes it.
    recipe: Option<DataPathOwned>,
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
            recipe: None,
        }
    }

    /// Takes `picked` of `place` as the entry to tell of, and what was read of it since the last frame.
    pub(crate) fn poll(&mut self, ctx: &Context, picked: Option<(&EntryInfoOwned, &DataPlaceOwned)>) {
        let at = picked.filter(|(entry, _)| is_told(entry)).map(|(entry, place)| (place, &entry.path));
        if self.asked.as_ref().map(|asked| (&asked.place, &asked.path)) != at {
            self.asked = at.map(|(place, path)| DetailAsked::new(place.clone(), path.clone()));
            self.picked_at = Some(sw_panels::window_time(ctx));
            (self.feed, self.shown, self.failed, self.refused) = (None, None, None, None);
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
                Ok(Came::Read(detail)) => (self.shown, self.failed) = (Some(detail), None),
                Ok(Came::WentBack) => self.refused = None,
                Err(error) => self.refused = Some(error.to_string()),
            }
        }
        if let Some(why) = sw_panels::failed_read(feed, ctx, RETRY) {
            self.failed = Some(why);
        }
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
            (Some(_), Some(detail)) => draw::Known::Detail(detail),
            (Some(_), None) => draw::Known::Reading,
        };
        match draw::ui(ui, &known) {
            Some(draw::Did::MoreColumns) => self.ask(ui.ctx(), DetailAsked::more_columns),
            Some(draw::Did::MoreVersions) => self.ask(ui.ctx(), DetailAsked::more_versions),
            Some(draw::Did::GoBack(version)) => self.go_back(version),
            Some(draw::Did::OpenRecipe) => {
                let here = self.asked.as_ref().filter(|asked| asked.place == DataPlaceOwned::Project);
                self.recipe = here.map(|asked| asked.path.clone());
            }
            None => {}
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
            self.refused = Some("Too many requests wait: try again once they are answered".to_owned());
        }
    }
}

/// Whether the project tells more of `entry` than the list does.
fn is_told(entry: &EntryInfoOwned) -> bool {
    matches!(entry.kind, EntryKindOwned::Table { .. } | EntryKindOwned::Grid { .. } | EntryKindOwned::File { .. })
}

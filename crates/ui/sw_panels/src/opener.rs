//! The widgets of the current layout that the window does not show yet (PLAT-9): `layouts.open_widget` adds one to
//! the layout, and the app opens a tab for each widget [Opener] hands it. For a widget to bring to the front (AI-28),
//! [Opener::finder] tells which tile is it, in whichever window looks for it.

use crate::changes::Changes;
use crate::tile::held;
use crate::{Api, Closing, Failed, Started, following, widget_kind};
use egui::Context;
use serde_json::Value;
use sw_api::sw_api_types::{RunId, SessionId, WidgetRefOwned, WidgetSourceOwned};
use sw_api::sw_layouts_api::LayoutError;
use sw_api::sw_session_api::ChangeKind;
use sw_commands::{Commands, Placement, REVEALS_MAX, Reveal};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_basics::calls::{Feed, Full};
use ve_widget::Widget;
use wire_weaver::call::CallError;

/// A widget the layout gained.
pub struct Opened {
    /// The widget as the layout names it.
    pub named: WidgetRefOwned,
    /// The widget, built from its kind, not yet initialized.
    pub widget: Box<dyn Widget>,
    /// The run of the track it is bound to, whose project it shows; `None` for one bound to a device or nothing.
    pub run: Option<RunId>,
    /// The project whose data it shows; `None` for one on anything else, or in a layout loaded.
    pub session: Option<SessionId>,
    /// Where it opens among the tiles; `None` for a tab.
    pub placement: Option<Placement>,
}

/// Reads of the layout a reveal waits for its widget: one under way when it was asked, and the next.
const REVEAL_READS: u8 = 2;

/// The field of `RoleWidget`, the widget of a device's panel, that says which panel it is.
const PANEL_KIND: &str = "panel_kind";

/// Follows the widgets of the current layout and builds each new one from its kind.
// TODO(PLAT-9): close a layout's widget when its tab closes, and place the tabs as the layout arranges them.
pub struct Opener {
    api: Api,
    commands: Commands,
    feed: Feed<Vec<WidgetRefOwned>, Failed, Changes>,
    /// The widgets of the layout as last read, each opened once.
    shown: Vec<WidgetRefOwned>,
    /// Where each of them that was built here is held.
    built: Vec<(WidgetRefOwned, usize)>,
    /// The layout's widgets closing.
    closing: Started<()>,
    /// The reveals of widgets not read yet, at most [REVEALS_MAX], each with the reads it still waits for.
    reveals: Vec<(Reveal, u8)>,
    /// The failed read was handed over: each failure once.
    told: bool,
}

impl Opener {
    /// Follows the layout of the session of `commands`, whose command API `api` is, from the first frame on.
    pub fn new(api: Api, commands: Commands) -> Self {
        let feed = following(api.clone(), |kind| *kind == ChangeKind::Layout);
        Self {
            api,
            commands,
            feed,
            shown: Vec::new(),
            built: Vec::new(),
            closing: Started::new(),
            reveals: Vec::new(),
            told: false,
        }
    }

    /// Closes `closing` in the layout, if the layout has it: a widget opened from a menu or a saved arrangement is a tile
    /// alone.
    ///
    /// # Errors
    ///
    /// [Full] while too many close.
    pub fn close(&mut self, closing: Closing) -> Result<(), Full> {
        let api = &self.api;
        self.closing.start(|| {
            api.run(Spec::command("layouts.close_widget"), move |root, cx| {
                let widget = closing.widget.clone();
                async move {
                    match root.layouts().close_widget(&cx, widget).await {
                        Ok(()) | Err(CallError::Api(LayoutError::UnknownWidget)) => Ok(()),
                        Err(error) => Err(error.into()),
                    }
                }
            })
        })
    }

    /// The widgets added to the layout since the last frame, each built from its kind; for one that could not be
    /// built, or a read that failed, why. Never blocks.
    pub fn poll(&mut self, ctx: &Context) -> Vec<Result<Opened, String>> {
        let (api, commands) = (&self.api, &self.commands);
        let failed = self.closing.poll().into_iter().filter_map(Result::err);
        let mut opened: Vec<_> = failed.map(|e| Err(format!("The layout still holds a widget removed: {e}"))).collect();
        for read in self.feed.poll(ctx, || widgets(api)) {
            // A read gives the widgets; a command of the feed, none is sent, would end here too.
            if let Ok(listed) = read {
                self.built.retain(|(widget, _)| listed.contains(widget));
                for widget in listed.iter().filter(|widget| !self.shown.contains(widget)) {
                    let built = build(widget, commands);
                    if let Ok(new) = &built {
                        let at = held(new.widget.as_ref());
                        // the place of one closed since is free for another
                        self.built.retain(|(_, place)| *place != at);
                        self.built.push((widget.clone(), at));
                    }
                    opened.push(built);
                }
                self.shown = listed;
                for (_, reads) in &mut self.reveals {
                    *reads = reads.saturating_sub(1);
                }
                self.reveals.retain(|(reveal, reads)| *reads > 0 || self.shown.contains(&reveal.widget));
            }
        }
        if self.feed.reading_mut().is_some_and(Promise::is_waiting) {
            self.told = false;
        } else if let Some(failure) = self.feed.read_failure()
            && !self.told
        {
            self.told = true;
            opened.push(Err(format!("The layout's widgets were not read: {failure}")));
        }
        opened
    }

    /// The widgets of the layout as last read.
    pub fn shown(&self) -> &[WidgetRefOwned] {
        &self.shown
    }

    /// Of the reveals `asked` now and those waiting, the ones whose widget [Self::poll] has handed over. The others wait:
    /// a widget may be asked to the front before the app has read that it opened.
    pub fn to_reveal(&mut self, asked: Vec<Reveal>) -> Vec<Reveal> {
        self.reveals.extend(asked.into_iter().map(|reveal| (reveal, REVEAL_READS)));
        let all = core::mem::take(&mut self.reveals);
        let (ready, waiting): (Vec<_>, Vec<_>) = all.into_iter().partition(|(reveal, _)| self.shown.contains(&reveal.widget));
        let over = waiting.len().saturating_sub(REVEALS_MAX);
        self.reveals = waiting.into_iter().skip(over).collect();
        ready.into_iter().map(|(reveal, _)| reveal).collect()
    }

    /// What finds the tile of `widget`, to ask in the window that may hold it.
    pub fn finder(&self, widget: &WidgetRefOwned) -> Finder {
        let same = self.shown.iter().filter(|shown| shown.kind == widget.kind && shown.source == widget.source);
        Finder {
            widget: widget.clone(),
            at: self.built.iter().find(|(built, _)| built == widget).map(|(_, held)| *held),
            is_alone: same.count() == 1,
        }
    }

    /// Whether `tile` is the kind of `widget` on its source, whatever the person set on it since.
    pub fn is_shown_as(widget: &WidgetRefOwned, tile: &dyn Widget) -> bool {
        let Some(kind) = widget_kind(widget.kind.as_str()) else {
            return false;
        };
        let fresh = (kind.spawn)(widget.source.as_ref());
        if fresh.typetag_name() != tile.typetag_name() {
            return false;
        }
        let blank = (kind.spawn)(None);
        // A tile gives no way back to its type; what is saved of it names its source.
        let saved = [fresh.as_ref(), blank.as_ref(), tile].map(serde_json::to_value);
        let [Ok(fresh), Ok(blank), Ok(tile)] = saved else {
            return false;
        };
        is_same(&fresh, &blank, &tile)
    }
}

/// Finds the tile of a widget of the layout among those of a window.
#[derive(Debug, Clone)]
pub struct Finder {
    widget: WidgetRefOwned,
    /// Where the tile [Opener::poll] built for it is held: it stays there while it is open.
    at: Option<usize>,
    /// The layout has no other widget of its kind on its source.
    is_alone: bool,
}

impl Finder {
    /// Whether `tile` is the one [Opener::poll] built for the widget, not another that shows the same.
    pub fn is_built(&self, tile: &dyn Widget) -> bool {
        self.at == Some(held(tile)) && Opener::is_shown_as(&self.widget, tile)
    }

    /// Whether `tile` shows what the widget does and the layout has no other that does: also one that a saved
    /// arrangement brought, or the copy of a tile in a window that runs by itself.
    pub fn is_only(&self, tile: &dyn Widget) -> bool {
        self.is_alone && Opener::is_shown_as(&self.widget, tile)
    }
}

/// Whether the saved `tile` has what sets `fresh`, a widget on a source, apart from `blank`, the same on none. A field in
/// which those two agree is a setting of the person's; the panel's kind is none.
fn is_same(fresh: &Value, blank: &Value, tile: &Value) -> bool {
    let Some(fields) = fresh.as_object() else {
        return fresh == tile;
    };
    let mut told = fields.iter().filter(|(name, value)| *name == PANEL_KIND || blank.get(name) != Some(*value));
    told.all(|(name, value)| tile.get(name) == Some(value))
}

/// The widgets of the current layout, on `api`'s runtime.
fn widgets(api: &Api) -> Promise<Vec<WidgetRefOwned>, Failed> {
    api.run(Spec::read("layouts.widgets"), |root, cx| async move {
        let listed = root.layouts().widgets(&cx).await?;
        Ok(listed.into_inner())
    })
}

/// `widget` built from its kind.
fn build(widget: &WidgetRefOwned, commands: &Commands) -> Result<Opened, String> {
    let kind = widget.kind.as_str();
    let known = widget_kind(kind).ok_or_else(|| format!("The layout opens a widget this app has not: {kind}"))?;
    let run = widget.source.as_ref().and_then(|source| match source {
        WidgetSourceOwned::Track(track) => Some(track.run),
        WidgetSourceOwned::Pair(pair) => Some(pair.x.run),
        WidgetSourceOwned::Device(_) | WidgetSourceOwned::Data(_) | WidgetSourceOwned::Unknown(_) => None,
    });
    let placement = commands.take_placement(widget);
    Ok(Opened {
        named: widget.clone(),
        widget: (known.spawn)(widget.source.as_ref()),
        run,
        session: commands.home_of(widget),
        placement,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sw_actors::{Actors, Settings};
    use sw_api::sw_api_types::{RoleOwned, SourceRefOwned, WIDGET_KIND_MAX};
    use sw_commands::Commands;
    use sw_session_host::{Clock as _, SystemClock, Threads};
    use ve_basics::calls::im_promise::{Manual, Runtime, Settings as PromiseSettings, Wake};
    use ww_api::prelude::MaxLen;

    /// The widgets a few frames hand over, by title; the runtime runs what is ready after each.
    fn frames(ctx: &Context, manual: &Manual, opener: &mut Opener) -> Vec<Result<&'static str, String>> {
        let mut opened = Vec::new();
        for _ in 0..4 {
            let mut shown = ctx.run_ui(egui::RawInput::default(), |ui| opened.extend(opener.poll(ui.ctx())));
            shown.textures_delta.clear();
            manual.settle();
        }
        opened.into_iter().map(|opened| opened.map(|o| o.widget.base_title())).collect()
    }

    /// Opens a widget of `kind` on the source `pw0` in the layout of `api`.
    fn open(api: &Api, manual: &Manual, kind: &str) {
        let kind: MaxLen<String, WIDGET_KIND_MAX> = MaxLen::new(kind.to_owned()).expect("short");
        let source = SourceRefOwned {
            role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
            path: MaxLen::new(String::new()).expect("short"),
        };
        let mut opened = api.layouts().open_widget(kind, Some(WidgetSourceOwned::Device(source)), None, None, None);
        manual.settle();
        assert!(opened.take().is_some_and(|opened| opened.is_ok()), "a kind of the app");
    }

    #[test]
    fn a_tile_is_told_by_its_source_whatever_was_set_on_it() {
        use serde_json::json;
        let blank = json!({ "type": "Uart", "role": "", "port": "", "send": { "crlf": false } });
        let fresh = json!({ "type": "Uart", "role": "pw0", "port": "a", "send": { "crlf": false } });
        let set = json!({ "type": "Uart", "role": "pw0", "port": "a", "send": { "crlf": true } });
        let other = json!({ "type": "Uart", "role": "pw0", "port": "b", "send": { "crlf": false } });
        assert!(is_same(&fresh, &blank, &set));
        assert!(!is_same(&fresh, &blank, &other));
        let panel = |kind: &str| json!({ "type": "RoleWidget", PANEL_KIND: kind, "place": { "role": "pw0", "path": "" } });
        assert!(
            !is_same(&panel("gpio"), &json!({ PANEL_KIND: "gpio", "place": {} }), &panel("power")),
            "another panel"
        );
    }

    #[test]
    fn the_view_a_link_to_a_device_opens_is_the_generic_one() {
        assert_eq!(Commands::DEVICE_VIEW, crate::DEVICE_API);
    }

    #[test]
    fn a_widget_asked_to_the_front_waits_until_it_is_open() {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        commands.set_widget_kinds(["blank-bank".to_owned()]);
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let api: Api = commands.caller().promises(runtime);
        let mut opener = Opener::new(api.clone(), commands.clone());
        let ctx = Context::default();
        frames(&ctx, &manual, &mut opener);
        open(&api, &manual, "blank-bank");
        open(&api, &manual, "blank-bank");
        let mut listed = api.layouts().widgets();
        manual.settle();
        let listed = listed.take().expect("answered").expect("readable").into_inner();
        let [first, second] = listed.as_slice() else {
            panic!("two are open: {listed:?}")
        };
        let reveal = Reveal { widget: second.clone(), session: commands.focused() };
        assert_eq!(opener.to_reveal(vec![reveal.clone()]), [], "the app has not read the layout");
        frames(&ctx, &manual, &mut opener);
        assert_eq!(opener.to_reveal(Vec::new()), [reveal]);
        assert_eq!(opener.to_reveal(Vec::new()), [], "once");
        let tile = (widget_kind("blank-bank").expect("registered").spawn)(None);
        assert!(!opener.finder(first).is_only(tile.as_ref()), "another shows the same");
    }

    #[test]
    fn each_widget_the_layout_gains_is_handed_over_once() {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        commands.set_widget_kinds(["blank-bank".to_owned(), "radar".to_owned()]);
        let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
        let api: Api = commands.caller().promises(runtime);
        let mut opener = Opener::new(api.clone(), commands.clone());
        let ctx = Context::default();
        assert_eq!(frames(&ctx, &manual, &mut opener), [], "the layout has none");

        open(&api, &manual, "blank-bank");
        assert_eq!(frames(&ctx, &manual, &mut opener), [Ok("Blank")]);
        open(&api, &manual, "radar");
        let unknown = "The layout opens a widget this app has not: radar".to_owned();
        assert_eq!(frames(&ctx, &manual, &mut opener), [Err(unknown)], "the commands know it, the app links none");
        assert_eq!(frames(&ctx, &manual, &mut opener), [], "each once");
    }
}

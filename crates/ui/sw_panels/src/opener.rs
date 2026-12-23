//! The widgets of the current layout that the window does not show yet (PLAT-9): `layouts.open_widget` adds one to
//! the layout, and the app opens a tab for each widget [Opener] hands it.

use crate::changes::Changes;
use crate::{Api, Closing, Failed, Started, following, widget_kind};
use egui::Context;
use sw_api::sw_api_types::{RunId, WidgetRefOwned, WidgetSourceOwned};
use sw_api::sw_layouts_api::LayoutError;
use sw_api::sw_session_api::ChangeKind;
use sw_commands::{Commands, Placement};
use ve_basics::calls::im_promise::{Promise, Spec};
use ve_basics::calls::{Feed, Full};
use ve_widget::Widget;
use wire_weaver::call::CallError;

/// A widget the layout gained.
pub struct Opened {
    /// The widget, built from its kind, not yet initialized.
    pub widget: Box<dyn Widget>,
    /// The run of the track it is bound to, whose project it shows; `None` for one bound to a device or nothing.
    pub run: Option<RunId>,
    /// Where it opens among the tiles; `None` for a tab.
    pub placement: Option<Placement>,
}

/// Follows the widgets of the current layout and builds each new one from its kind.
// TODO(PLAT-9): close a layout's widget when its tab closes, and place the tabs as the layout arranges them.
pub struct Opener {
    api: Api,
    commands: Commands,
    feed: Feed<Vec<WidgetRefOwned>, Failed, Changes>,
    /// The widgets of the layout as last read, each opened once.
    shown: Vec<WidgetRefOwned>,
    /// The layout's widgets closing.
    closing: Started<()>,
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
            closing: Started::new(),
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
                let new = listed.iter().filter(|widget| !self.shown.contains(widget));
                opened.extend(new.map(|widget| build(widget, commands)));
                self.shown = listed;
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
        WidgetSourceOwned::Device(_) | WidgetSourceOwned::Unknown(_) => None,
    });
    let placement = commands.take_placement(widget);
    Ok(Opened { widget: (known.spawn)(widget.source.as_ref()), run, placement })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sw_actors::{Actors, Settings};
    use sw_api::sw_api_types::{RoleOwned, SourceRefOwned, WIDGET_KIND_MAX};
    use sw_commands::{Clock as _, Commands, SystemClock, Threads};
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
        let mut opened = api.layouts().open_widget(kind, Some(WidgetSourceOwned::Device(source)), None);
        manual.settle();
        assert!(opened.take().is_some_and(|opened| opened.is_ok()), "a kind of the app");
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

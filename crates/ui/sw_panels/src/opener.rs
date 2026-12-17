//! The widgets of the current layout that the window does not show yet (PLAT-9): `layouts.open_widget` adds one to
//! the layout, and the app opens a tab for each widget [Opener] hands it.

use crate::changes::Changes;
use crate::{Api, following, widget_kind};
use egui::Context;
use sw_api::sw_api_types::WidgetRefOwned;
use sw_api::sw_session_api::ChangeKind;
use ve_basics::calls::Feed;
use ve_widget::Widget;
use wire_weaver::CallContext;

/// What a read of the layout's widgets gave: the widgets, or why it failed.
type Read = Result<Vec<WidgetRefOwned>, String>;

/// Follows the widgets of the current layout and builds each new one from its kind.
// TODO(PLAT-9): close a layout's widget when its tab closes, and place the tabs as the layout arranges them.
pub struct Opener {
    api: Api,
    feed: Feed<Read, Changes>,
    /// The widgets of the layout as last read, each opened once.
    shown: Vec<WidgetRefOwned>,
}

impl Opener {
    /// Follows the layout of `api`'s session from the first frame on.
    pub fn new(api: Api) -> Self {
        let feed = following(api.clone(), |kind| *kind == ChangeKind::Layout);
        Self { api, feed, shown: Vec::new() }
    }

    /// The widgets added to the layout since the last frame, each built from its kind, not yet initialized; for one
    /// that could not be built, or a read that failed, why. Never blocks.
    pub fn poll(&mut self, ctx: &Context) -> Vec<Result<Box<dyn Widget>, String>> {
        let api = &self.api;
        let mut opened = Vec::new();
        for read in self.feed.poll(ctx, || widgets(api.clone())) {
            match read {
                Ok(listed) => {
                    let new = listed.iter().filter(|widget| !self.shown.contains(widget));
                    opened.extend(new.map(build));
                    self.shown = listed;
                }
                Err(error) => opened.push(Err(format!("The layout's widgets were not read: {error}"))),
            }
        }
        opened
    }
}

/// The widgets of the current layout.
async fn widgets(api: Api) -> Read {
    let listed = api.layouts().widgets(&CallContext::local()).await;
    listed.map(|widgets| widgets.into_inner()).map_err(|error| error.to_string())
}

/// `widget` built from its kind.
fn build(widget: &WidgetRefOwned) -> Result<Box<dyn Widget>, String> {
    let kind = widget.kind.as_str();
    let known = widget_kind(kind).ok_or_else(|| format!("The layout opens a widget this app has not: {kind}"))?;
    Ok((known.spawn)(widget.source.as_ref()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    use sw_actors::{Actors, Settings};
    use sw_api::sw_api_types::{RoleOwned, SourceRefOwned, WIDGET_KIND_MAX, WidgetSourceOwned};
    use sw_commands::{Clock as _, Commands, SystemClock, Threads};
    use ww_api::prelude::MaxLen;

    /// The widgets a few frames hand over, by title.
    fn frames(ctx: &Context, opener: &mut Opener) -> Vec<Result<&'static str, String>> {
        let mut opened = Vec::new();
        for _ in 0..4 {
            let mut shown = ctx.run_ui(egui::RawInput::default(), |ui| opened.extend(opener.poll(ui.ctx())));
            shown.textures_delta.clear();
        }
        opened.into_iter().map(|widget| widget.map(|w| w.base_title())).collect()
    }

    /// Opens a widget of `kind` on the source `pw0` in the layout of `api`.
    fn open(api: &Api, kind: &str) {
        let kind: MaxLen<String, WIDGET_KIND_MAX> = MaxLen::new(kind.to_owned()).expect("short");
        let source = SourceRefOwned {
            role: RoleOwned(MaxLen::new("pw0".to_owned()).expect("short")),
            path: MaxLen::new(String::new()).expect("short"),
        };
        let opened =
            futures_lite::future::block_on(api.layouts().open_widget(&CallContext::local(), kind, Some(WidgetSourceOwned::Device(source))));
        opened.expect("a kind of the app");
    }

    #[test]
    fn each_widget_the_layout_gains_is_handed_over_once() {
        let clock = Arc::new(SystemClock::new());
        let actors = Actors::new("roman", Settings::default(), clock.now()).expect("the person joins");
        let commands = Commands::new(Arc::new(actors), clock, Arc::new(Threads), [1; 16]);
        commands.set_widget_kinds(["blank-bank".to_owned(), "radar".to_owned()]);
        let api: Api = Arc::new(commands.served());
        let mut opener = Opener::new(api.clone());
        let ctx = Context::default();
        assert_eq!(frames(&ctx, &mut opener), [], "the layout has none");

        open(&api, "blank-bank");
        assert_eq!(frames(&ctx, &mut opener), [Ok("Blank")]);
        open(&api, "radar");
        let unknown = "The layout opens a widget this app has not: radar".to_owned();
        assert_eq!(frames(&ctx, &mut opener), [Err(unknown)], "the commands know it, the app links none");
        assert_eq!(frames(&ctx, &mut opener), [], "each once");
    }
}

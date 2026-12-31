//! The link of the panel with the timeline: the packet selected in one is selected in the other.
//!
//! The views of a project share one selection. An item selected there on the panel's track, or on another frames track of the
//! same capture such as a packet lane, is a packet of the panel too.

use egui::Context;
use eventfull_view::{Selection, ViewLink};
use sw_api::sw_capture_api::ItemPlace;
use sw_api_types::{ItemRef, TrackRef};
use sw_capture::Tick;
use sw_commands::Commands;
use sw_timeline_ui::{Drawing, Follow, draws, view_context};

/// The panel's side of the link.
pub(crate) struct Link {
    commands: Commands,
    track: TrackRef,
    /// The project of the track, whichever is in front.
    follow: Follow,
    view: Option<ViewLink>,
    /// The one item selected at the last look, or selected from here.
    seen: Option<ItemRef>,
}

impl Link {
    /// The link of the panel on `track`, read through `commands`.
    pub(crate) fn new(commands: Commands, track: TrackRef) -> Self {
        Self {
            commands,
            track,
            follow: Follow::default(),
            view: None,
            seen: None,
        }
    }

    /// Begins a frame of the panel in the window of `ctx`; [Drawing::end] ends it.
    pub(crate) fn draws(&mut self, ctx: &Context) -> Drawing {
        self.follow.look(Some(&self.commands), Some(self.track.run), &mut self.view);
        draws(ctx, self.follow.captures(&self.commands).clock().key())
    }

    /// The packet that was selected in another view since the last look; what is selected as the panel opens counts.
    pub(crate) fn look(&mut self, ctx: &Context) -> Option<ItemPlace> {
        let captures = self.follow.captures(&self.commands);
        let context = view_context(ctx, captures.clock().key());
        let shared = match self.view.as_mut().filter(|view| view.context().same(&context)) {
            Some(view) => view.take()?,
            None => {
                self.view = Some(ViewLink::new(&context));
                context.get().1
            }
        };
        let item = match shared.selection.items() {
            [item] => Some(*item),
            _ => None,
        };
        if item == self.seen {
            return None;
        }
        self.seen = item;
        // a track that does not read says so in the list
        sw_net::same_packet(&captures, item?, self.track).ok().flatten()
    }

    /// Selects `packet`, picked in the panel, on the timeline.
    pub(crate) fn tell(&mut self, packet: ItemPlace) {
        let captures = self.follow.captures(&self.commands);
        let Some(view) = &mut self.view else { return };
        let Ok(Some(item)) = sw_net::item_of(&captures, packet) else {
            return;
        };
        view.push(|shared| {
            shared.selection = Selection::item(item);
            shared.cursor = Some(Tick(packet.at.raw()));
        });
        self.seen = Some(item);
    }
}

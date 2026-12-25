//! The Decoders panel (DEC-1): the decoders the app has, and those at work on tracks.

use crate::model::{self, Ask, Done};
use crate::view::{self, Chosen, Status};
use egui::{Id, Ui};
use exact_units::Millis;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use sw_api::sw_session_api::ChangeKind;
use sw_panels::{Api, Changes, Failed};
use ve_basics::calls::Feed;
use ve_basics::calls::im_promise::Spec;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

/// How soon a read that failed is made again.
const AGAIN: Millis<u32> = Millis::new(3_000);

/// How soon the rates of attached decoders are read again.
const RATE_AGAIN: Millis<u32> = Millis::new(1_000);

/// The menu's entry of the Decoders panel.
pub const DECODERS_INFO: WidgetInfo = WidgetInfo {
    base_title: "Decoders",
    group_path: "",
    tags: &["decoder", "protocol", "decode"],
    spawn_fn: || Box::new(DecodersWidget::default()),
};
inventory::submit!(DECODERS_INFO);

/// The Decoders panel in a tile; it reads the session again at each start.
#[derive(Default, Serialize, Deserialize)]
pub struct DecodersWidget {
    #[serde(skip)]
    panel: Option<Decoders>,
    #[serde(skip)]
    home: sw_panels::Home,
}

#[typetag::serde]
impl Widget for DecodersWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        self.panel = sw_panels::api(cx, &self.home).map(Decoders::new);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        DECODERS_INFO.base_title
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::show(self, ui, |widget| widget.panel.as_mut(), Decoders::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The decoders the app has: attach one to tracks, see how far it read, detach it.".to_owned(),
            ..FrameSpec::default()
        }
    }
}

/// The panel over the session's commands.
struct Decoders {
    api: Api,
    calls: Feed<Done, Failed, Changes>,
    status: Status,
    chosen: Chosen,
}

impl Decoders {
    fn new(api: Api) -> Self {
        let shows = |kind: &ChangeKind| {
            matches!(
                kind,
                ChangeKind::Sources | ChangeKind::Jobs | ChangeKind::Devices | ChangeKind::Roles | ChangeKind::Scripts
            )
        };
        let calls = sw_panels::following(api.clone(), shows);
        Self { api, calls, status: Status::default(), chosen: Chosen::new() }
    }

    /// A frame: takes the answers that came, draws the panel, and sends what the person asked for.
    fn ui(&mut self, ui: &mut Ui) {
        let ctx = ui.ctx().clone();
        let api = &self.api;
        for done in self.calls.poll(&ctx, || sw_panels::run(api, Spec::read("decoders.panel"), model::read)) {
            match done {
                Ok(Done::Read(shown)) => {
                    // a rate changes with time alone
                    if shown.attached.iter().any(|one| one.rate.is_some()) {
                        self.calls.read_within(&ctx, RATE_AGAIN.into());
                    }
                    self.status.shown = Some(shown);
                    self.status.unread = None;
                }
                Ok(Done::Sent(sent)) => {
                    self.status.last = Some(sent);
                    self.calls.read_within(&ctx, Duration::ZERO);
                }
                Err(failure) => self.status.last = Some(Err(format!("The request failed: {failure}"))),
            }
        }
        if let Some(why) = sw_panels::failed_read(&mut self.calls, &ctx, AGAIN) {
            self.status.unread = Some(why);
        }
        if self.calls.commands_waiting() == 0 {
            self.status.waiting = None;
        }
        if let Some(ask) = view::draw(ui, &self.status, &mut self.chosen) {
            self.send(ask);
        }
    }

    fn send(&mut self, ask: Ask) {
        let (api, waiting) = (&self.api, ask.clone());
        let sent = self
            .calls
            .send(|| sw_panels::spawn(api, ask.request(), move |caller| sw_panels::answered(model::send(caller, ask))));
        match sent {
            Ok(()) => (self.status.waiting, self.status.last) = (Some(waiting), None),
            Err(_full) => self.status.last = Some(Err("Not sent: too many requests wait".to_owned())),
        }
    }
}

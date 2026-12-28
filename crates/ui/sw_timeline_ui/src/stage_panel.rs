//! The Start page tile (SCR-13): plays the text a person or an agent tried out, before it is the start page.

use crate::stage::{Look, StageView, controls, stopped};
use crate::start_page::on_stage;
use egui::{Id, Ui};
use serde::{Deserialize, Serialize};
use sw_commands::{Commands, StageStop};
use sw_panels::{Api, Home, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget, WidgetInfo};

/// The tile's title.
const TITLE: &str = "Start page";

const STAGE_INFO: WidgetInfo = WidgetInfo {
    base_title: TITLE,
    group_path: "",
    tags: &["start page", "stage", "script", "demo"],
    spawn_fn: || Box::new(StagePanel::default()),
};
inventory::submit!(STAGE_INFO);

inventory::submit!(WidgetKind {
    kind: sw_script_track_ui::STAGE,
    about: "Plays a script as a start page: the text tried out last, on a session of its own",
    traits: &[],
    spawn: |_source| Box::new(StagePanel::default()),
});

/// The tile. It plays nothing before a text is tried: the layout keeps none.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct StagePanel {
    #[serde(skip)]
    commands: Option<Commands>,
    #[serde(skip)]
    api: Option<Api>,
    #[serde(skip)]
    home: Home,
    /// The try that plays, by its number, and its text.
    #[serde(skip)]
    tried: Option<sw_commands::Tried>,
    #[serde(skip)]
    view: Option<StageView>,
    /// Why the try stopped.
    #[serde(skip)]
    stop: Option<StageStop>,
}

impl StagePanel {
    /// Plays the try under way from its start.
    fn play(&mut self, ctx: &egui::Context, commands: &Commands) {
        self.stop = None;
        self.view = self.tried.as_ref().map(|tried| StageView::play(ctx, commands, (&tried.text, on_stage)));
    }
}

#[typetag::serde]
impl Widget for StagePanel {
    fn init(&mut self, cx: &Context) {
        self.commands = sw_panels::commands(cx);
        self.home = Home::of(cx);
        self.api = sw_panels::api(cx, &self.home);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
        // the widgets on the stage draw with the window they were made in
        if let Some(commands) = self.commands.clone() {
            self.play(ctx, &commands);
        }
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let Some((commands, api)) = self.commands.clone().zip(self.api.clone()) else {
            ui.label("No session: the tile plays a start page over an open session.");
            return;
        };
        let tried = commands.start_tried();
        if tried.as_ref().map(|tried| tried.number) != self.tried.as_ref().map(|tried| tried.number) {
            self.tried = tried;
            self.play(ui.ctx(), &commands);
        }
        if self.tried.is_none() {
            ve_theme::props::hint(ui, "Press Try over a script shown as a start page: it plays here.");
            return;
        }
        let mut is_anew = false;
        ui.horizontal_wrapped(|ui| match &mut self.view {
            Some(view) => is_anew = controls(ui, view),
            None => {
                let help = "Plays the text tried last anew. A page that stopped does not start again by itself";
                is_anew = ui.add(ve_theme::ActionButton::new("Play again", help)).clicked();
            }
        });
        if let Some(stop) = &self.stop {
            ve_theme::props::notice(ui, Tone::Warn, stopped("Your start page", stop));
        }
        let area = ui.available_rect_before_wrap();
        if let Some(Look::Stopped(stop)) = self.view.as_mut().map(|view| view.show(ui, area, (api.runtime(), &self.home))) {
            (self.view, self.stop) = (None, Some(stop));
            ui.ctx().request_repaint();
        }
        ui.advance_cursor_after_rect(area);
        if is_anew {
            self.play(ui.ctx(), &commands);
        }
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "Plays the start page you design, on a session of its own that is never saved. It stops with this tile.".to_owned(),
            ..FrameSpec::default()
        }
    }
}

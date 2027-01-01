//! The view in a tile: its kind, and what a layout saves of it.

use crate::panel::Panel;
use crate::reading::Around;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_api_types::WidgetSourceOwned;
use sw_commands::Commands;
use sw_linked_ui::linked::{self, Bound, Follow};
use sw_linked_ui::names::lane_name;
use sw_linked_ui::{missing_ui, remove_ui};
use sw_panels::{Api, Home, WidgetKind};
use sw_turns::ORIENTATION_VIEW;
use ve_theme::Tone;
use ve_view3d::Camera;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Owner, Widget};

/// What the view is headed before its track is known.
const TITLE: &str = "Orientation";

inventory::submit!(WidgetKind {
    kind: ORIENTATION_VIEW,
    about: "The model of a track that says an orientation, under the pointer, at the playhead or live",
    traits: &[],
    spawn: |source| Box::new(OrientationWidget { bound: Bound::of(source), ..OrientationWidget::default() }),
});

/// One track as a model that turns.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct OrientationWidget {
    /// Settings: the track.
    bound: Option<Bound>,
    /// Visual: where the model is looked at from; none until it was drawn.
    camera: Option<Camera>,
    /// The name of the track, once its project is found.
    #[serde(skip)]
    name: Option<String>,
    #[serde(skip)]
    panel: Option<Panel>,
    #[serde(skip)]
    follow: Follow,
    #[serde(skip)]
    commands: Option<Commands>,
    #[serde(skip)]
    api: Option<Api>,
    #[serde(skip)]
    home: Home,
}

/// Whether `widget` is an Orientation view.
pub fn is_orientation(widget: &dyn Widget) -> bool {
    widget.typetag_name() == "OrientationWidget"
}

impl OrientationWidget {
    /// A view of `track`.
    pub fn on(track: sw_api_types::TrackRef) -> Self {
        Self { bound: Some(Bound::from(track)), ..Self::default() }
    }

    /// How the last frame turned the model, as w, x, y and z; `None` while it drew none.
    pub fn turned(&self) -> Option<[f32; 4]> {
        let turn = self.panel.as_ref()?.turned()?;
        Some([turn.w, turn.x, turn.y, turn.z])
    }

    /// What a layout names the view bound to.
    fn source(&self) -> Option<WidgetSourceOwned> {
        self.bound.map(|bound| WidgetSourceOwned::Track(bound.track()))
    }
}

#[typetag::serde]
impl Widget for OrientationWidget {
    fn init(&mut self, cx: &Context) {
        self.home = Home::of(cx);
        self.follow.init(cx, &self.home);
        self.api = sw_panels::api(cx, &self.home);
        self.commands = sw_panels::commands(cx);
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
        if let Some(panel) = &mut self.panel {
            panel.moved(&self.home);
        }
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        self.name.as_ref().map_or_else(|| TITLE.into(), |name| format!("{TITLE}: {name}").into())
    }

    /// Follows its project before every frame, also in a tab behind: its tile has its owner undrawn.
    fn logic(&mut self, _cx: &Context) {
        self.follow.look(self.commands.as_ref(), self.bound.map(|bound| bound.track().run), &mut self.panel);
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        let Some(track) = self.bound.map(Bound::track) else {
            ve_theme::props::notice(ui, Tone::Crit, "This view names no track: open it with Show large in the menu of a lane.");
            remove_ui(ui, self, (ORIENTATION_VIEW, None));
            return;
        };
        let Some(commands) = self.commands.clone() else {
            ve_theme::props::notice(ui, Tone::Crit, "No session: the app gave this view no command API.");
            return;
        };
        let captures = self.follow.captures(&commands);
        self.follow.look_for(ui.ctx(), &captures, &[track]);
        if let Some(missing) = self.follow.missing() {
            self.panel = None;
            missing_ui(ui, self, missing, (ORIENTATION_VIEW, self.source()));
            return;
        }
        let Some(project) = self.follow.project() else { return };
        self.name = Some(lane_name(&captures, track.track));
        let drawing = linked::draws(ui.ctx(), captures.clock().key());
        let panel = self.panel.get_or_insert_with(|| Panel::new(&self.home, self.camera));
        let around = Around { commands: &commands, captures: &captures, project, track };
        panel.ui(ui, (around, self.api.as_ref()));
        self.camera = panel.camera().or(self.camera);
        drawing.end(ui.ctx());
    }

    fn owner(&self) -> Option<Owner> {
        self.follow.owner(self.commands.as_ref()?)
    }

    fn frame_spec(&self) -> FrameSpec {
        FrameSpec {
            about: "The thing whose orientation a track says, as it stood under the pointer over its lane, else at the playhead, else \
                    now. The long nose is X, the orange side Y and the fin Z. Drag to turn the view, with the middle button to move \
                    it; the wheel zooms. Where the track has no value, no model is drawn."
                .to_owned(),
            ..FrameSpec::default()
        }
    }
}

//! The panel as a widget of the app's tiles: the dedicated view of eventfull's `AudioInputApi`, which the device view
//! opens on a sound card mounted under a role with `layouts.open_widget("audio-input", {role, ""})`; it keeps the role
//! with its tab.

use crate::panel::AudioInPanel;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_panels::{TraitName, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The widget's kind in a layout.
pub use sw_panels::AUDIO_INPUT;

/// The crate of the trait the panel shows.
pub const AUDIO_INPUT_CRATE: &str = "eventfull_audio_in";

/// The trait the panel shows.
pub const AUDIO_INPUT_TRAIT: &str = "AudioInputApi";

/// The tab's title when it names no role.
const TITLE: &str = "Audio input";

inventory::submit!(WidgetKind {
    kind: AUDIO_INPUT,
    about: "A sound card's input: its probe, the format and settings it records with, its levels and clock while it \
            records, and what scales, mutes, holds or limits it",
    traits: &[TraitName { krate: AUDIO_INPUT_CRATE, name: AUDIO_INPUT_TRAIT }],
    spawn: |source| {
        let role = sw_panels::device_source(source).map(|source| source.role.0.as_str()).unwrap_or_default();
        Box::new(AudioInWidget::new(role.to_owned()))
    },
});

/// Whether `widget` is the panel of the card of `role`.
pub fn is_input_of(widget: &dyn Widget, role: &str) -> bool {
    // the tab's text starts with the role once the panel knows its endpoint, and ends with it before
    widget.base_title() == TITLE && widget.widget_text().text().split(' ').any(|word| word == role)
}

/// Where the panel of `role` notes the frame it drew last.
fn drawn_id(role: &str) -> Id {
    Id::new(("audio-input-drawn", role))
}

/// Whether the panel of the card of `role` was drawn this frame or the one before: its tab is in front.
pub fn was_drawn(ctx: &egui::Context, role: &str) -> bool {
    let drawn = ctx.data(|data| data.get_temp::<u64>(drawn_id(role)));
    drawn.is_some_and(|drawn| drawn.saturating_add(1) >= ctx.cumulative_frame_nr())
}

/// The panel of the sound card of one role.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AudioInWidget {
    role: String,
    #[serde(skip)]
    panel: Option<AudioInPanel>,
    #[serde(skip)]
    home: sw_panels::Home,
}

impl AudioInWidget {
    /// The panel of the card of `role`; it reaches the card once the app gives it the session.
    pub fn new(role: String) -> Self {
        Self { role, ..Self::default() }
    }
}

#[typetag::serde]
impl Widget for AudioInWidget {
    fn init(&mut self, cx: &Context) {
        self.home = sw_panels::Home::of(cx);
        let role = self.role.clone();
        self.panel = sw_panels::api(cx, &self.home).map(|api| AudioInPanel::new(api, role));
    }

    fn moved(&mut self, ctx: &egui::Context) {
        self.home.moved(ctx);
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        let name = self.panel.as_ref().and_then(AudioInPanel::endpoint_name);
        match (self.role.is_empty(), name) {
            (true, _) => TITLE.into(),
            (false, Some(name)) => format!("{} {name}", self.role).into(),
            (false, None) => format!("{TITLE} {}", self.role).into(),
        }
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        sw_panels::tile::tell(ui, self, sw_panels::tile::Is::Panel);
        if self.role.is_empty() {
            ve_theme::props::notice(ui, Tone::Crit, "This panel names no sound card: open it from a device's API.");
            return;
        }
        let frame = ui.ctx().cumulative_frame_nr();
        ui.ctx().data_mut(|data| data.insert_temp(drawn_id(&self.role), frame));
        sw_panels::show(self.panel.as_mut(), ui, AudioInPanel::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        let panel = self.panel.as_ref();
        let phase = panel.map(|panel| ("state".to_owned(), panel.phase().word().to_owned()));
        let format = panel
            .and_then(AudioInPanel::format_set)
            .map(|format| ("format".to_owned(), sw_audio_in::words::format(&format)));
        let notices = panel.map(AudioInPanel::notices).filter(|count| *count > 0);
        let stats = phase
            .into_iter()
            .chain(format)
            .chain(notices.map(|count| ("notices".to_owned(), count.to_string())));
        FrameSpec {
            about: "One sound card's input: its probe, the format and settings it records with, its levels, clock and \
                    counters while it records, and its notices, all read over the card's API."
                .to_owned(),
            stats: stats.collect(),
            ..FrameSpec::default()
        }
    }
}

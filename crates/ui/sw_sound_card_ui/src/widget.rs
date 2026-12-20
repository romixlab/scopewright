//! The view as a widget of the app's tiles: the dedicated view of eventfull's `AudioInputApi`, which the device view
//! opens on a sound card mounted under a role with `layouts.open_widget("sound-card", {role, ""})`; it keeps the role
//! with its tab.

use crate::panel::SoundCardPanel;
use egui::{Id, Ui, WidgetText};
use serde::{Deserialize, Serialize};
use sw_panels::{TraitName, WidgetKind};
use ve_theme::Tone;
use ve_widget::context::Context;
use ve_widget::{FrameSpec, Widget};

/// The widget's kind in a layout.
pub const SOUND_CARD: &str = "sound-card";

/// The crate of the trait the view shows.
pub const AUDIO_INPUT_CRATE: &str = "eventfull_audio_in";

/// The trait the view shows.
pub const AUDIO_INPUT_TRAIT: &str = "AudioInputApi";

/// The tab's title when it names no role.
const TITLE: &str = "Sound card";

inventory::submit!(WidgetKind {
    kind: SOUND_CARD,
    about: "A sound card's input: what scales, mutes, holds or limits it, the format it records and how its inputs \
            are set on the hardware",
    traits: &[TraitName { krate: AUDIO_INPUT_CRATE, name: AUDIO_INPUT_TRAIT }],
    spawn: |source| {
        let role = sw_panels::device_source(source).map(|source| source.role.0.as_str()).unwrap_or_default();
        Box::new(SoundCardWidget::new(role.to_owned()))
    },
});

/// The view of the sound card of one role.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SoundCardWidget {
    role: String,
    #[serde(skip)]
    panel: Option<SoundCardPanel>,
}

impl SoundCardWidget {
    /// The view of the card of `role`; it reaches the card once the app gives it the session.
    pub fn new(role: String) -> Self {
        Self { role, panel: None }
    }
}

#[typetag::serde]
impl Widget for SoundCardWidget {
    fn init(&mut self, cx: &Context) {
        let role = self.role.clone();
        self.panel = sw_panels::api(cx).map(|api| SoundCardPanel::new(api, role));
    }

    fn base_title(&self) -> &'static str {
        TITLE
    }

    fn widget_text(&self) -> WidgetText {
        if self.role.is_empty() {
            TITLE.into()
        } else {
            format!("{TITLE} {}", self.role).into()
        }
    }

    fn ui(&mut self, ui: &mut Ui, _cx: &Context, _id: Id) {
        if self.role.is_empty() {
            ve_theme::props::notice(ui, Tone::Crit, "This view names no sound card: open it from a device's API.");
            return;
        }
        sw_panels::show(self.panel.as_mut(), ui, SoundCardPanel::ui);
    }

    fn frame_spec(&self) -> FrameSpec {
        let panel = self.panel.as_ref();
        let format = panel.and_then(SoundCardPanel::format_set).map(|format| format.to_string());
        let notices = panel.map(SoundCardPanel::notices).filter(|count| *count > 0);
        let stats = format
            .map(|format| ("format".to_owned(), format))
            .into_iter()
            .chain(notices.map(|count| ("notices".to_owned(), count.to_string())));
        FrameSpec {
            about: "One sound card's input: its notices before and while it records, the format a recording asks \
                    for, and how its inputs are set on the hardware, which each recording keeps."
                .to_owned(),
            stats: stats.collect(),
            ..FrameSpec::default()
        }
    }
}

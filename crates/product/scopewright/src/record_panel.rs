//! The Record panel as the left panel's tool (REC-21): its settings, what it remembers of each device (REC-22), and where
//! a click in it leads outside of it. Its keys and actions are in [crate::record], the ways into it in [crate::inputs].

use eframe::egui;
use egui::{Ui, UiBuilder, vec2};
use std::collections::BTreeSet;
use sw_api::sw_api_types::SourceRefOwned;
use sw_audio_in_ui::{Knobs, PanelApi, SettingsPage, SoundParts};
use sw_camera_in_ui::CameraParts;
use sw_commands::{Commands, Keeper};
use sw_panels::{Home, LaneHost, LaneLooks};
use sw_record_ui::{RecordPanel, Ticks, Way};
use sw_settings::RecordSettings;
use ve_app::Shell;
use ve_theme::Tokens;

use crate::sound;

/// The least height the panel is drawn at, in points: a lower tool scrolls as a whole.
const HEIGHT_MIN: f32 = 160.0;

/// The tool: the panel, and the system's settings page it opens.
pub(crate) struct RecordTool {
    panel: RecordPanel,
    /// The window of the panel, whose GPU its lanes draw with; nowhere before the first poll.
    home: Home,
    page: SettingsPage,
    /// A click asked for the Devices page.
    asks_devices: bool,
}

impl RecordTool {
    /// The panel of `commands`' window, calling through `api`.
    pub(crate) fn new(commands: &Commands, api: sw_panels::Api) -> Self {
        let asks = PanelApi::asking_all_on(commands, api.runtime().clone());
        let cards = SoundParts::new(asks).with_knobs(Box::new(KeptKnobs(commands.keeper())));
        let cameras = CameraParts::new(api.clone(), commands.clone());
        let home = Home::default();
        let lanes = LaneHost::new(commands.clone(), home.clone(), LaneLooks::default());
        let panel = RecordPanel::new(api, vec![Box::new(cards), Box::new(cameras)]);
        Self {
            panel: panel.with_ticks(Box::new(KeptTicks(commands.keeper()))).with_lanes(lanes),
            home,
            page: SettingsPage::default(),
            asks_devices: false,
        }
    }

    /// Follows what records while the panel is hidden too; why the system's settings page did not open, once.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Option<String> {
        if self.home.ctx().is_none() {
            self.home.moved(ctx);
        }
        self.panel.poll(ctx);
        self.page.poll(ctx)
    }

    /// Unfolds and selects `input`; starts nothing.
    pub(crate) fn open_at(&mut self, input: &SourceRefOwned) {
        self.panel.open_at(input);
    }

    /// Draws the panel in the room the tool shows, so its list scrolls under Record and Stop, which stay.
    pub(crate) fn ui(&mut self, ui: &mut Ui, settings: RecordSettings) {
        self.panel.use_settings(settings);
        let tokens = Tokens::of(ui.ctx(), ui.ctx().theme());
        // the tool is a scroll area with this margin above and below
        let height = (ui.clip_rect().height() - 2.0 * tokens.space.s).floor().max(HEIGHT_MIN);
        let (room, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
        ui.scope_builder(UiBuilder::new().max_rect(room), |ui| self.panel.ui(ui));
        match self.panel.take_way() {
            Some(Way::Devices) => self.asks_devices = true,
            Some(Way::Privacy) => self.page.open_privacy(),
            None => {}
        }
    }

    /// Whether a click asked for the Devices page since the last call.
    pub(crate) fn takes_devices(&mut self) -> bool {
        std::mem::take(&mut self.asks_devices)
    }
}

/// The ticks as the app keeps them with each device.
struct KeptTicks(Keeper);

impl Ticks for KeptTicks {
    fn of(&self, device: &str) -> BTreeSet<String> {
        self.0.of(device).ticked
    }

    fn keep(&self, device: &str, paths: &BTreeSet<String>) {
        let paths = paths.clone();
        self.0.change(device, move |kept| kept.ticked.clone_from(&paths));
    }
}

/// The answers on the gain knobs as the app keeps them with each device.
struct KeptKnobs(Keeper);

impl Knobs for KeptKnobs {
    fn of(&self, id: &str) -> Option<bool> {
        self.0.of(&sound::key(id)).has_knob
    }

    fn keep(&mut self, id: &str, has: Option<bool>) {
        self.0.change(&sound::key(id), move |kept| kept.has_knob = has);
    }
}

/// Closes the audio input tiles a layout of an earlier version holds in `shell`; the input of one of them, which the
/// Record panel shows in their place.
pub(crate) fn take_old_tiles(shell: &mut Shell) -> Option<SourceRefOwned> {
    let role = shell.widgets().find_map(sw_audio_in_ui::old_tile_role)?;
    shell.retain(|widget, _| sw_audio_in_ui::old_tile_role(widget).is_none());
    crate::inputs::sound_input(&role)
}

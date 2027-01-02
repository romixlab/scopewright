//! What the panel puts on a lane's head ([Heads]): the settings of a result lane, on its facts line, a spectrogram's
//! channel switch, the sign, M and S of a sound track, and the sign of a recording that did not go on.

#[cfg(not(target_arch = "wasm32"))]
use crate::sounds::{self, SoundHead};
use egui::{Role, ScrollArea, Ui, WidgetInfo};
use eventfull_timeline::widget::{HeadExtras, LaneActionChosen};
use sw_capture::eventfull_store::LaneTrack;
use sw_jobs::heads::{ChannelSwitch, Head};
use ve_theme::Tip;

/// The tallest the switch's list of channels grows before it scrolls, in points.
const LIST_MAX_PX: f32 = 240.0;

/// The room between the switch's text and its edge, in points.
const SWITCH_PAD: egui::Vec2 = egui::vec2(2.0, 0.0);

/// The heads' texts and switches in a frame.
#[derive(Debug, Default)]
pub(crate) struct Heads {
    /// What each result lane says of its settings (TL-249), on its head's facts line (TL-320).
    pub(crate) texts: Vec<Head>,
    /// The channel switch of each spectrogram of a series with several channels (TL-284).
    pub(crate) channels: Vec<ChannelSwitch>,
    /// What each sound track of the project shown does as the timeline plays (FILE-19); the web build plays none.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) sounds: Vec<SoundHead>,
    /// The lanes whose recording waits for its device, or did not go on with it (TL-4).
    pub(crate) waiting: Vec<sw_commands::WaitingLane>,
}

impl Heads {
    /// Whether no head has a switch or a button on it.
    pub(crate) fn no_switch(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.sounds.is_empty() {
            return false;
        }
        self.channels.is_empty() && !crate::stuck::is_any(&self.waiting)
    }

    /// Adds what the head of `track` has to `ui`, a right-to-left row; the lane menu's entry that stands for
    /// the channel picked or the button clicked, if one was.
    pub(crate) fn show(&self, track: LaneTrack, ui: &mut Ui) -> Option<LaneActionChosen> {
        #[cfg(not(target_arch = "wasm32"))]
        let button = self.sounds.iter().find(|head| sounds::is_on(head, track)).and_then(|head| head.show(ui));
        #[cfg(target_arch = "wasm32")]
        let button: Option<String> = None;
        let switch = self.channels.iter().find(|switch| switch.track == track.track);
        let id = switch.and_then(|switch| channel_switch(switch, ui));
        let clicked = button.or(id).map(|id| LaneActionChosen { track, id });
        clicked.or(crate::stuck::clicked(&self.waiting, track, ui))
    }
}

/// All that a frame puts on the heads, and what was clicked there.
pub(crate) struct OnHeads<'a> {
    pub(crate) heads: &'a Heads,
    /// The filters of the lanes (TL-380).
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) filters: &'a crate::lane_filters::LaneFilters,
    /// The scripts that wait for an item of a lane (SCR-15).
    pub(crate) waits: &'a sw_script_track_ui::OnHeads,
    /// The keep rules of the tracks (REC-27).
    pub(crate) keep: &'a crate::keep_rules::KeepRules,
    /// The entry of a lane's menu that the click stands for.
    pub(crate) clicked: Option<LaneActionChosen>,
}

impl OnHeads<'_> {
    /// Whether no head has anything.
    pub(crate) fn is_empty(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.filters.is_empty() {
            return false;
        }
        self.keep.is_empty() && self.waits.is_empty() && self.heads.no_switch()
    }
}

impl HeadExtras for OnHeads<'_> {
    fn head_extra(&mut self, track: LaneTrack, ui: &mut Ui) {
        let clicked = self.heads.show(track, ui);
        #[cfg(not(target_arch = "wasm32"))]
        let clicked = clicked.or(self.filters.chip(track, ui));
        let clicked = clicked.or(self.keep.sign(track, ui));
        self.waits.show(track, ui);
        self.clicked = clicked.or(self.clicked.take());
    }
}

/// Draws `switch`: the channel read as a button that opens the list of them. The id of another one picked.
fn channel_switch(switch: &ChannelSwitch, ui: &mut Ui) -> Option<String> {
    let mut picked = None;
    let name = |channel: u32| format!("ch{}", channel.saturating_add(1));
    // small, so that the lane's name keeps most of the head
    let text = egui::RichText::new(format!("{}\u{23F7}", name(switch.now))).small();
    let kept = std::mem::replace(&mut ui.spacing_mut().button_padding, SWITCH_PAD);
    let button = ui.menu_button(text, |ui| {
        ui.spacing_mut().button_padding = kept;
        ScrollArea::vertical().max_height(LIST_MAX_PX).show(ui, |ui| {
            for (channel, id) in &switch.offered {
                let name = format!("Channel {}", channel.saturating_add(1));
                let chosen = ui.radio(*channel == switch.now, name.as_str());
                let chosen = Tip::new(name).text("Computes the spectrogram again from this channel of the track.").show(chosen);
                if chosen.clicked() {
                    picked = (*channel != switch.now).then(|| id.clone());
                    ui.close();
                }
            }
        });
    });
    let response = Tip::new("Spectrogram channel")
        .text("The channel of the track this spectrogram shows. Click to pick another.")
        .show(button.response);
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, "Spectrogram channel"));
    picked
}

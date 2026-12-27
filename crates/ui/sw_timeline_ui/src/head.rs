//! What the panel puts on a lane's head ([Heads]): the settings of a result lane, on its facts line, a spectrogram's
//! channel switch, and the sign, M and S of a sound track.

#[cfg(not(target_arch = "wasm32"))]
use crate::sounds::{self, SoundHead};
use egui::{ScrollArea, Ui, WidgetInfo, WidgetType};
use eventfull_timeline::widget::LaneActionChosen;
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
}

impl Heads {
    /// Whether no head has a switch or a button on it.
    pub(crate) fn no_switch(&self) -> bool {
        #[cfg(not(target_arch = "wasm32"))]
        if !self.sounds.is_empty() {
            return false;
        }
        self.channels.is_empty()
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
        Some(LaneActionChosen { track, id: button.or(id)? })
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
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Spectrogram channel"));
    picked
}

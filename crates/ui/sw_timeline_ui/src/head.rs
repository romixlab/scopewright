//! What the panel puts on a lane's head ([Heads]): the settings that set a result lane apart from its siblings, and a
//! spectrogram's channel switch.

use egui::{ScrollArea, Ui, WidgetInfo, WidgetType};
use eventfull_timeline::widget::LaneActionChosen;
use sw_capture::eventfull_store::LaneTrack;
use sw_jobs::heads::{ChannelSwitch, Head};

/// The tallest the switch's list of channels grows before it scrolls, in points.
const LIST_MAX_PX: f32 = 240.0;

/// The room between the switch's text and its edge, in points.
const SWITCH_PAD: egui::Vec2 = egui::vec2(2.0, 0.0);

/// The heads' texts and switches in a frame.
#[derive(Debug, Default)]
pub(crate) struct Heads {
    /// What sets each result lane apart from its siblings (TL-249).
    pub(crate) texts: Vec<Head>,
    /// The channel switch of each spectrogram of a series with several channels (TL-284).
    pub(crate) channels: Vec<ChannelSwitch>,
}

impl Heads {
    /// Whether no head has anything on it.
    pub(crate) fn is_empty(&self) -> bool {
        self.texts.is_empty() && self.channels.is_empty()
    }

    /// Adds what the head of `track` has to `ui`, a right-to-left row; the lane menu's entry that stands for the
    /// channel picked, if one was.
    pub(crate) fn show(&self, track: LaneTrack, ui: &mut Ui) -> Option<LaneActionChosen> {
        let switch = self.channels.iter().find(|switch| switch.track == track.track);
        let id = switch.and_then(|switch| channel_switch(switch, ui));
        if let Some(head) = self.texts.iter().find(|head| head.track == track.track) {
            ui.label(&head.text).on_hover_text(&head.hover);
        }
        Some(LaneActionChosen { track, id: id? })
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
                let chosen = ui
                    .radio(*channel == switch.now, format!("Channel {}", channel.saturating_add(1)))
                    .on_hover_text("Computes the spectrogram again from this channel of the track.");
                if chosen.clicked() {
                    picked = (*channel != switch.now).then(|| id.clone());
                    ui.close();
                }
            }
        });
    });
    let response = button
        .response
        .on_hover_text("The channel of the track this spectrogram shows. Click to pick another.");
    response.widget_info(|| WidgetInfo::labeled(WidgetType::ComboBox, true, "Spectrogram channel"));
    picked
}

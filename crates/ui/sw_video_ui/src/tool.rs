//! The film tool's button and the small menu that stands open while the tool is taken.

use crate::choices::{Choices, RATES, choices, set_choices};
use crate::microphone::{Chosen, Ears, Microphone};
use crate::panel::frame;
use egui::{Align2, Area, Context, Id, LayerId, Order, Rect, RichText, Ui, Vec2, vec2};
use ve_theme::icons::ph;
use ve_theme::menu::Picture;
use ve_theme::props::Checkbox;
use ve_theme::segments::{Segment, Segments};
use ve_theme::{ActionButton, Tokens, UiExt as _};

/// The width of the menu, in points.
const WIDTH: f32 = 260.0;

/// The side of the button's picture, in points: that of the drawing tools beside it.
const PICTURE: f32 = 16.0;

/// Draws the film tool's button from the left of `ui`'s room and as high as it, off for the reason `off`: where it is, and
/// whether it was clicked. `key` is the key that does the same.
pub fn tool_button(ui: &Ui, key: &str, off: Option<&str>) -> (Rect, bool) {
    let room = ui.max_rect();
    let shown = segments(room.height(), key, off).show_at(ui, ui.painter(), room.min);
    (shown.rect(), shown.picked.is_some())
}

/// The width [tool_button] takes.
pub fn tool_width(ctx: &Context) -> f32 {
    segments(0.0, "", None).measure(&ctx.layer_painter(LayerId::background())).x
}

/// The button as a piece of a bar `height` high.
fn segments(height: f32, key: &str, off: Option<&str>) -> Segments<()> {
    let tip = "Films a tile, an area or the window. The data recording is the red button.";
    let picture = Picture::icon(ph::VIDEO_CAMERA, Vec2::splat(PICTURE));
    let button = Segment::picture(picture, "Video", tip).key(key).off_because(off);
    Segments::new("sw_video_ui.tool").actions([((), button)]).in_bar(height)
}

/// The menu of the film tool: made when the tool is taken, dropped when it is given back, and the microphone with it.
pub struct ToolMenu {
    microphone: Microphone,
}

impl ToolMenu {
    /// Open, with the microphone off.
    pub fn new(ctx: &Context) -> Self {
        Self { microphone: Microphone::new(choices(ctx).card) }
    }

    /// Draws the menu above `beside`, the tool's button, or at the window's top where there is none; whether the person
    /// films the whole window, which is off for the reason `off`.
    pub fn show(&mut self, ctx: &Context, ears: &Ears<'_>, (beside, off): (Option<Rect>, Option<&str>)) -> bool {
        let t = Tokens::of(ctx, ctx.theme());
        let area = Area::new(Id::unique("sw_video_ui.menu").with(ctx.viewport_id()))
            .order(Order::Foreground)
            .constrain(true);
        let area = match beside {
            Some(button) => area.pivot(Align2::LEFT_BOTTOM).fixed_pos(button.left_top() - vec2(0.0, t.space.m)),
            None => area.anchor(Align2::CENTER_TOP, vec2(0.0, t.chrome.top_bar + t.space.l)),
        };
        let shown = area.show(ctx, |ui| {
            frame(&t).show(ui, |ui| {
                ui.set_width(WIDTH);
                self.entries(ui, ears, off)
            })
        });
        shown.inner.inner
    }

    fn entries(&mut self, ui: &mut Ui, ears: &Ears<'_>, off: Option<&str>) -> bool {
        ui.label(RichText::new("Record video").strong());
        ui.muted_label("Click a tile or the head of a lane, or drag an area. Esc cancels");
        let off = off.or(self.microphone.is_on().then_some("A video with your voice shows a tile, a lane or an area"));
        let window = ActionButton::new("This window", "Films the whole window, with all its tiles").disabled_because(off);
        let is_window = ui.add(window).clicked();
        let mut chosen = choices(ui.ctx());
        rate(ui, &mut chosen);
        ui.add(Checkbox::new(&mut chosen.pointer, "Show the pointer").tooltip("The mouse pointer is on the video"));
        let tip = "The sound of the lane that plays is on the video. It comes from the recorded data, not from the loudspeaker";
        ui.add(Checkbox::new(&mut chosen.sound, "With the sound that plays").tooltip(tip));
        let mut is_on = self.microphone.is_on();
        let tip = "Your voice is on the video, as a sound of its own. Off, no card listens. Use headphones, else the sound that \
                   plays is heard twice";
        if ui.add(Checkbox::new(&mut is_on, "Microphone").tooltip(tip)).changed() {
            self.microphone.switch(ears, is_on);
        }
        self.microphone.show(ui, ears);
        if self.microphone.is_on()
            && let Some(card) = self.microphone.picked()
        {
            chosen.card = Some(card.to_owned());
        }
        set_choices(ui.ctx(), chosen);
        is_window
    }

    /// The card the film gets; `None` with the microphone off.
    ///
    /// # Errors
    ///
    /// As [Microphone::take].
    pub fn voice(&mut self) -> Result<Option<Chosen>, String> {
        self.microphone.take()
    }
}

/// Draws the choice of the frame rate.
fn rate(ui: &mut Ui, chosen: &mut Choices) {
    let items = RATES.map(|rate| {
        let tip = format!("At most {} frames a second. A view that stands still takes fewer", rate.get());
        (rate, Segment::text(rate.get().to_string(), tip).named(format!("{} frames a second", rate.get())))
    });
    ui.horizontal(|ui| {
        if let Some(rate) = Segments::new("sw_video_ui.rate").choice(&chosen.rate, items).show(ui).picked {
            chosen.rate = rate;
        }
        ui.muted_label("frames a second");
    });
}

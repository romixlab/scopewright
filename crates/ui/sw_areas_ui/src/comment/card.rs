//! What a comment on an area is about, for its card in the thread (TL-364): the picture, the tile it was drawn on and
//! what lay under it as text.
//!
//! The texts are what the app showed, whoever wrote them, and a project may come from anywhere: they are drawn as plain
//! text, without the characters that are not seen or turn the text around.

use egui::{ColorImage, Context, CursorIcon, Image, Label, RichText, ScrollArea, Sense, TextureHandle, TextureOptions, Ui, Vec2, vec2};
use sw_api::sw_items::area_note::AreaNoteOwned;
use sw_api_types::{EntryRef, SessionId, is_hidden};
use sw_commands::{AreaPixels, AreaShown, Commands};
use sw_panels::{Api, Failed, Started};
use ve_theme::{ActionButton, Tip, UiExt as _};

/// Height the picture has at most, in points.
const PICTURE_HEIGHT_MAX: f32 = 120.0;
/// Height the context has at most before it scrolls, in points.
const CONTEXT_HEIGHT_MAX: f32 = 96.0;
/// Why a tile the comment does not name cannot be opened again.
const NO_SOURCE: &str = "The comment does not say what the tile showed";

/// How the tile a comment was drawn on stands now, as the app knows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Stand {
    /// It is open, in front or not.
    Open,
    /// It is closed, and its kind and source can be opened again.
    Closed,
    /// It cannot be opened, for this reason.
    Lost(String),
}

/// What the person asks for on the card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    /// The tile comes to the front.
    Front,
    /// The tile opens again from its kind and source.
    Reopen,
}

/// What a comment is about, once it is read.
enum About {
    /// It is being read.
    Reading,
    /// It is on no area, or gone.
    Nothing,
    /// It could not be read.
    Failed(String),
    /// It is on an area.
    Area(Box<Shown>),
}

/// What a comment on an area is about, ready to draw.
struct Shown {
    note: AreaNoteOwned,
    /// The tile as the card names it.
    tile: String,
    context: String,
    pixels: Option<AreaPixels>,
    /// The picture on the graphics card, from its first frame on, and the context of the windows it is loaded in:
    /// another one, as after the timeline moved to another window, does not know it.
    texture: Option<(Context, TextureHandle)>,
}

/// The part of a thread's card that shows what its comment is about. It reads that once, off the frame.
pub struct Card {
    comment: EntryRef,
    about: About,
    reading: Started<Option<AreaShown>>,
}

impl Card {
    /// The part for the comment `comment` of the open project `project`, read with `commands` on the runtime of `api`.
    pub fn new((commands, api): (&Commands, &Api), project: SessionId, comment: EntryRef) -> Self {
        let mut reading = Started::with_max(1);
        let commands = commands.clone();
        let read = move |_| async move { commands.area_shown(project, comment).await.map_err(Failed::from) };
        let started = reading.start(|| sw_panels::spawn(api, "area.shown", read));
        let about = started.map_or_else(|full| About::Failed(full.to_string()), |()| About::Reading);
        Self { comment, about, reading }
    }

    /// The comment it is of.
    pub fn comment(&self) -> EntryRef {
        self.comment
    }

    /// The tile the comment was drawn on, to find it or to open it again; `None` until it is read, and for a comment on
    /// no area.
    pub fn note(&self) -> Option<&AreaNoteOwned> {
        match &self.about {
            About::Area(shown) => Some(&shown.note),
            About::Reading | About::Nothing | About::Failed(_) => None,
        }
    }

    /// Draws it; what the person asks for. `stand` says how the tile stands now. A comment on no area draws nothing.
    pub fn show(&mut self, ui: &mut Ui, stand: impl FnOnce(&AreaNoteOwned) -> Stand) -> Option<Ask> {
        self.poll(ui);
        match &mut self.about {
            About::Nothing => None,
            About::Reading => {
                ui.muted_label("Reading what it is about");
                None
            }
            About::Failed(why) => {
                ui.muted_label(format!("What it is about was not read: {why}"));
                None
            }
            About::Area(shown) => {
                let stand = stand(&shown.note);
                ui.push_id(self.comment, |ui| shown.ui(ui, &stand)).inner
            }
        }
    }

    /// Takes what was read.
    fn poll(&mut self, ui: &Ui) {
        for read in self.reading.poll() {
            self.about = match read {
                Ok(Some(shown)) => About::Area(Box::new(Shown::new(shown))),
                Ok(None) => About::Nothing,
                Err(failure) => About::Failed(failure.to_string()),
            };
        }
        if !self.reading.is_empty() {
            ui.ctx().request_repaint();
        }
    }
}

impl Shown {
    fn new(AreaShown { note, picture }: AreaShown) -> Self {
        let tile = match (note.kind.is_empty(), note.title.is_empty()) {
            (_, false) => plain(note.title.as_str()),
            (false, true) => plain(note.kind.as_str()),
            (true, true) => "the window".to_owned(),
        };
        let context = plain(note.context.as_str());
        Self { note, tile, context, pixels: picture, texture: None }
    }

    fn ui(&mut self, ui: &mut Ui, stand: &Stand) -> Option<Ask> {
        let pictured = self.picture(ui, stand);
        let tiled = self.tile(ui, stand);
        if !self.context.is_empty() {
            ScrollArea::vertical().id_salt("context").max_height(CONTEXT_HEIGHT_MAX).show(ui, |ui| {
                ui.add(Label::new(RichText::new(&self.context).monospace().small()).wrap());
            });
        }
        pictured.or(tiled)
    }

    /// The picture, small; a click brings an open tile to the front.
    fn picture(&mut self, ui: &mut Ui, stand: &Stand) -> Option<Ask> {
        let Some(pixels) = &self.pixels else {
            ui.muted_label("Its picture cannot be read");
            return None;
        };
        self.texture.take_if(|(loaded_in, _)| loaded_in != ui.ctx());
        let (_, texture) = self.texture.get_or_insert_with(|| {
            let image = ColorImage::from_rgb(pixels.size, &pixels.rgb);
            let texture = ui.ctx().load_texture("area.comment", image, TextureOptions::LINEAR);
            (ui.ctx().clone(), texture)
        });
        let size = small(texture.resolution_vec2(), ui.available_width());
        let is_open = *stand == Stand::Open;
        let name = format!("Picture of {}", self.tile);
        let sense = if is_open { Sense::click() } else { Sense::hover() };
        let picture = ui.add(Image::new(&*texture).fit_to_exact_size(size).sense(sense).alt_text(name.clone()));
        let does = if is_open {
            "What you drew around, as it was. A click brings the tile to the front"
        } else {
            "What you drew around, as it was. Its tile is closed"
        };
        let mut picture = Tip::new(name).text(does).show(picture);
        if is_open {
            picture = picture.on_hover_cursor(CursorIcon::PointingHand);
        }
        (is_open && picture.clicked()).then_some(Ask::Front)
    }

    /// The tile's name, which brings it to the front, or the offer to open it again.
    fn tile(&self, ui: &mut Ui, stand: &Stand) -> Option<Ask> {
        if self.note.kind.is_empty() {
            ui.muted_label(format!("On {}", self.tile));
            return None;
        }
        if *stand == Stand::Open {
            let link = Tip::new(self.tile.as_str())
                .text("Brings the tile to the front")
                .show(ui.link(format!("On {}", self.tile)));
            return link.clicked().then_some(Ask::Front);
        }
        let off = match stand {
            Stand::Lost(why) => Some(why.as_str()),
            Stand::Open | Stand::Closed => self.note.source.is_none().then_some(NO_SOURCE),
        };
        let again = ActionButton::new(format!("Open {} again", self.tile), "Opens a tile of the same kind on the same source");
        ui.add(again.disabled_because(off)).clicked().then_some(Ask::Reopen)
    }
}

/// `size` made to fit the card's `width` and [PICTURE_HEIGHT_MAX], never bigger than it is.
fn small(size: Vec2, width: f32) -> Vec2 {
    let most = vec2(width.max(1.0), PICTURE_HEIGHT_MAX);
    size * (most / size).min_elem().min(1.0)
}

/// `text` without the characters that are not seen or turn it around; lines and columns stay.
fn plain(text: &str) -> String {
    let is_shown = |c: &char| matches!(c, '\n' | '\t') || !(c.is_control() || is_hidden(*c));
    text.chars().filter(is_shown).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_fits_the_card_and_keeps_its_shape() {
        assert_eq!(small(vec2(400.0, 100.0), 200.0), vec2(200.0, 50.0));
        assert_eq!(small(vec2(200.0, 480.0), 200.0), vec2(50.0, 120.0));
        assert_eq!(small(vec2(20.0, 10.0), 200.0), vec2(20.0, 10.0), "a small one stays as it is");
    }

    #[test]
    fn a_text_from_a_project_cannot_turn_the_card_around() {
        assert_eq!(plain("I2C\u{202e}1\n0x48\t\u{1b}[31mok"), "I2C1\n0x48\t[31mok");
    }
}

//! What a person draws on the axis across: places, regions and bands (DATA-18).
//!
//! The values stand apart from the drawing: [item] is one of them, [place] says where they lie and what a move makes of
//! them, [history] is their undo, and [state] holds them for a plot. [hands] takes the pointer and the keyboard, [bar]
//! has the buttons of the bar over the plot and the fields of the line under it, which [fields] shows without a plot, and
//! [paint] alone draws.
//!
//! Which gesture is whose: the handles lie along the upper edge of the area, and the height of the chosen band has one
//! at its middle. A press on a handle is the handle's. Everywhere else, also on the lines and the shades, the plot has
//! its pan, its box with Shift, its click on a row and its double-click, and the wheel zooms over a handle too.

mod bar;
mod fields;
mod hands;
mod history;
mod item;
mod paint;
mod place;
mod say;
mod state;

use super::PlotView;
use super::read::Scene;
use egui::{Rect, Response, Shape, Ui};
use eventfull_table_api::{DrawnBandsOwned, DrawnPlacesOwned, DrawnRegionsOwned};
pub use fields::DrawnFields;
pub use hands::drawing_has_keys;
pub(super) use state::Drawing;
use ve_theme::Tokens;
use ww_si::Count;
use ww_si::units::Item;

/// What the line under a plot says of the handles, after what it says of the plot.
const HINT: &str = " The handles at the upper edge move what is drawn.";

/// A setting drawn in a plot. Each knows the unit of the axis it was drawn on.
#[derive(Debug, Clone, PartialEq)]
pub enum Drawn {
    /// Single places, such as the knots of a baseline.
    Places(DrawnPlacesOwned),
    /// Stretches, such as what a baseline leaves out.
    Regions(DrawnRegionsOwned),
    /// Bands, such as those a fit starts from.
    Bands(DrawnBandsOwned),
}

/// What is drawn on a plot, and how many there may be.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnOn {
    /// What is drawn now.
    pub value: Drawn,
    /// The most that may be drawn; the contract's own limit holds beside it.
    pub items_max: Count<Item, u16>,
}

impl Drawn {
    /// How many there are.
    pub fn len(&self) -> usize {
        match self {
            Self::Places(drawn) => drawn.places.len(),
            Self::Regions(drawn) => drawn.regions.len(),
            Self::Bands(drawn) => drawn.bands.len(),
        }
    }

    /// Whether nothing is drawn.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The unit of the axis it was drawn on, empty for none.
    pub fn unit(&self) -> &str {
        match self {
            Self::Places(drawn) => &drawn.unit,
            Self::Regions(drawn) => &drawn.unit,
            Self::Bands(drawn) => &drawn.unit,
        }
    }
}

impl PlotView {
    /// Lets a person draw `on` on the axis across: handles, buttons, fields and the keyboard change it, and
    /// [Self::drawn] gives what came of it. With `None` nothing is drawn.
    ///
    /// Giving the same one again costs nothing, so a caller may do it each frame. The caller gives back what it took
    /// from [Self::drawn]. Another value takes the place of what is drawn, ends the steps that could be undone, and
    /// waits for a hand that is dragging to let go.
    pub fn draw_on(&mut self, on: Option<DrawnOn>) {
        match (on, &mut self.drawing) {
            (Some(on), Some(drawing)) => drawing.set(on),
            (Some(on), none) => *none = Some(Drawing::new(on)),
            (None, drawing) => *drawing = None,
        }
    }

    /// The line under the plot with the numbers of the one that is chosen.
    pub(super) fn drawn_line(&mut self, ui: &mut Ui) {
        if let Some(drawing) = &mut self.drawing {
            drawing.fields_line(ui);
        }
    }

    /// How many lines [Self::drawn_line] takes.
    pub(super) const fn drawn_lines(&self) -> usize {
        if self.drawing.is_some() { 1 } else { 0 }
    }

    /// Begins a frame of what is drawn, after the bar over the plot: Escape gives back what a gesture changed, and the axes
    /// of the last frame go until [Self::draw_hands] has new ones.
    pub(super) fn begin_drawing(&mut self, ui: &Ui) {
        if let Some(drawing) = &mut self.drawing {
            drawing.escape(ui);
            drawing.forget_axes();
        }
    }

    /// The handles over `area`, after the parts of the plot: what lies on top gets the pointer.
    pub(super) fn draw_hands(&mut self, ui: &Ui, area: &Response, scene: &Scene) {
        if let Some(drawing) = &mut self.drawing {
            drawing.hands(ui, area, scene);
        }
    }

    /// The shades of what is drawn over `area`, for under the curves.
    pub(super) fn drawn_under(&self, ui: &Ui, area: Rect) -> Shape {
        let shades = self.drawing.as_ref().map(|drawing| drawing.shades(ui.painter(), area, &Tokens::of_ui(ui)));
        Shape::Vec(shades.unwrap_or_default())
    }

    /// Paints the handles, over the curves.
    pub(super) fn paint_handles(&self, ui: &Ui, area: Rect) {
        if let Some(drawing) = &self.drawing {
            drawing.paint_handles(ui.painter(), area, &Tokens::of_ui(ui));
        }
    }

    /// The numbers of the one that is held or pointed at, for the line under the plot.
    pub(super) fn drawn_says(&self) -> Option<String> {
        self.drawing.as_ref()?.says()
    }

    /// What the line under the plot says of the handles while there may be any.
    pub(super) fn drawn_hint(&self) -> &'static str {
        if self.drawing.is_some() { HINT } else { "" }
    }

    /// What is drawn, once after it changed; while a handle is dragged, in each frame that moved it.
    pub fn drawn(&mut self) -> Option<Drawn> {
        self.drawing.as_mut()?.take()
    }
}

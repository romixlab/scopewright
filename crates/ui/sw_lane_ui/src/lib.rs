//! Small lanes in a panel: a device's value over the last seconds, drawn as the timeline draws it (TL-379).
//!
//! A panel makes a [PanelLane] for each of its lanes in each frame and shows it on the [LaneHost] of its device. The lanes
//! of a window share one reader of the project's live values and one painter. A lane keeps the span and the scale the
//! person chose with the layout, tells the commands what it shows, and takes the look a command wants.

use egui::{Response, Sense, Ui, Vec2, WidgetInfo, WidgetType};
use eventfull_timeline::small::{Extremes, LanePoint, LaneState, SIZE_DEFAULT};
use sw_live::LiveItem;
use sw_panels::LaneHost;
use ww_si::Millis;

// The edges of the crate map; each `as _` goes once code names the crate.
use eventfull_gpu as _;
use sw_api as _;
use sw_capture as _;
use sw_commands as _;

/// The spans a lane offers, shortest first.
pub const SPANS: [Millis<u32>; 3] = [Millis::new(8_000), Millis::new(30_000), sw_live::SPAN_MAX];

/// A small lane of a panel, made anew each frame.
#[expect(dead_code, reason = "TL-379: the drawing reads what the panel sets")]
#[must_use = "a lane draws nothing until it is shown"]
pub struct PanelLane<'a> {
    name: &'a str,
    item: &'a LiveItem,
    field: Option<&'a str>,
    limit: Option<f64>,
    size: Vec2,
    refused: Option<&'a str>,
}

/// What a lane shows, for the value a panel writes beside it.
#[derive(Debug, Clone)]
pub struct Shown {
    /// egui's answer for the whole lane.
    pub response: Response,
    /// The newest value; `None` before the first.
    pub newest: Option<LanePoint>,
    /// The lowest and highest of the values it shows.
    pub extremes: Option<Extremes>,
    /// How it stands.
    pub state: LaneState,
}

impl<'a> PanelLane<'a> {
    /// The lane of the live value `item`, called `name`, which no other lane of the panel is.
    pub fn new(name: &'a str, item: &'a LiveItem) -> Self {
        Self {
            name,
            item,
            field: None,
            limit: None,
            size: SIZE_DEFAULT,
            refused: None,
        }
    }

    /// The number in the value, by its path there: `current`.
    pub fn field(mut self, field: &'a str) -> Self {
        self.field = Some(field);
        self
    }

    /// A dashed line at a limit of the device, in the lane's unit.
    pub fn limit(mut self, limit: Option<f64>) -> Self {
        self.limit = limit;
        self
    }

    /// Its size in points.
    pub fn size(mut self, size: Vec2) -> Self {
        self.size = size;
        self
    }

    /// Why the device gives no such value, said in place of the graph: "This firmware does not have it".
    pub fn refused(mut self, why: Option<&'a str>) -> Self {
        self.refused = why;
        self
    }

    /// Draws it on `host`, and carries out what the person chose.
    pub fn show(self, ui: &mut Ui, _host: &LaneHost) -> Shown {
        let (_, response) = ui.allocate_exact_size(self.size, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(WidgetType::Other, ui.is_enabled(), self.name));
        // TODO(TL-379): the window's reader and painter, the kept look, the click, and what the commands are told
        Shown {
            response,
            newest: None,
            extremes: None,
            state: self.refused.map_or(LaneState::Waiting, |why| LaneState::Refused(why.to_owned())),
        }
    }
}

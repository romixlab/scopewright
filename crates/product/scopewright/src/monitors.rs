//! The monitors of this PC, and the windows of a layout that are off all of them: one from another desk, or with a monitor
//! that is gone, comes back to one that is there (PLAT-9).

use eframe::egui::{Context, Pos2, Rect, Vec2, vec2};
use serde_json::{Value, json};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::Arc;
use ve_native::WindowCx;

use crate::arrange::{read_rect, write_rect};

/// What of a window has to be on a monitor for the person to take it by, in points: its title and a part of its width.
const SEEN: Vec2 = vec2(120.0, 24.0);

/// The size of a popped out tile whose layout says none, in points.
const TILE: Vec2 = vec2(480.0, 320.0);

/// Where the monitors are, in points of the desktop; none where the system does not say.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Monitors(Vec<Rect>);

/// Asks the system for the monitors. Holds the app's window no longer than the app does.
pub(crate) struct Screens(Option<Ask>);

/// The monitors now, for a ui at this zoom.
type Ask = Box<dyn Fn(f32) -> Monitors + Send>;

impl Screens {
    /// Those the window `cc` can be on; none in a test.
    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn of(cc: &WindowCx<'_>) -> Self {
        let window = cc.winit_window().map(Arc::downgrade);
        Self(window.map(|window| -> Ask {
            Box::new(move |zoom| {
                let Some(window) = window.upgrade() else {
                    return Monitors::default();
                };
                let scale = window.scale_factor() * f64::from(zoom);
                let monitors = window.available_monitors().map(|monitor| {
                    let (at, size) = (monitor.position().to_logical::<f32>(scale), monitor.size().to_logical::<f32>(scale));
                    Rect::from_min_size(Pos2::new(at.x, at.y), vec2(size.width, size.height))
                });
                Monitors(monitors.filter(|monitor| monitor.is_positive()).collect())
            })
        }))
    }

    /// A browser tells no page of them.
    #[cfg(target_arch = "wasm32")]
    pub(crate) fn of(_cc: &WindowCx<'_>) -> Self {
        Self(None)
    }

    /// The monitors now, in the points of `ctx`.
    pub(crate) fn now(&self, ctx: &Context) -> Monitors {
        self.0.as_ref().map(|ask| ask(ctx.zoom_factor())).unwrap_or_default()
    }
}

impl Monitors {
    /// `rect`, moved onto the nearest monitor when none shows its title, and no larger than that one. As it is without a
    /// monitor known.
    fn brought_back(&self, rect: Rect) -> Rect {
        let title = Rect::from_min_size(rect.min, vec2(rect.width(), SEEN.y));
        let is_seen = |monitor: &&Rect| {
            let seen = monitor.intersect(title);
            seen.width() >= SEEN.x.min(rect.width()) && seen.height() >= SEEN.y
        };
        if self.0.iter().any(|monitor| is_seen(&monitor)) {
            return rect;
        }
        let far = |monitor: &&Rect| monitor.distance_sq_to_pos(rect.center());
        let Some(monitor) = self.0.iter().min_by(|a, b| far(a).total_cmp(&far(b))) else {
            return rect;
        };
        let size = rect.size().min(monitor.size());
        let room = monitor.max - size;
        let min: Pos2 = rect.min.max(monitor.min).min(room);
        Rect::from_min_size(min, size)
    }
}

/// Brings the windows of `arrangement`, a layout's, that no one of `monitors` shows back to the nearest: those of projects, and
/// those of a tile alone in its window.
pub(crate) fn bring_back(arrangement: &mut Value, monitors: &Monitors) {
    for window in arrangement.get_mut("windows").and_then(Value::as_array_mut).into_iter().flatten() {
        if let Some(rect) = window.get_mut("rect")
            && let Some(read) = read_rect(rect)
        {
            *rect = write_rect(monitors.brought_back(read));
        }
    }
    let Some(desks) = arrangement.get_mut("shell").and_then(|shell| shell.get_mut("desks")) else {
        return;
    };
    for page in desks.as_object_mut().into_iter().flat_map(|desks| desks.values_mut()) {
        for desk in page.as_object_mut().into_iter().flat_map(|pages| pages.values_mut()) {
            let slots = desk.get_mut("widgets").and_then(|widgets| widgets.get_mut("slots"));
            for slot in slots.and_then(Value::as_array_mut).into_iter().flatten() {
                bring_tile_back(slot, monitors);
            }
        }
    }
}

/// As [bring_back], of the tile `slot`.
fn bring_tile_back(slot: &mut Value, monitors: &Monitors) {
    let Some(frame) = slot.get_mut("frame") else { return };
    let is_alone = frame.get("placement").and_then(|place| place.get("alone")).and_then(Value::as_bool) == Some(true);
    let pair = |field: &str| {
        let both = frame.get(field)?.as_array()?;
        let [x, y] = both.as_slice() else { return None };
        Some(vec2(x.as_f64()? as f32, y.as_f64()? as f32))
    };
    let (Some(at), size) = (pair("window_pos").filter(|_| is_alone), pair("window_size")) else {
        return;
    };
    let was = Rect::from_min_size(at.to_pos2(), size.unwrap_or(TILE));
    let is = monitors.brought_back(was);
    if is.min != was.min {
        frame["window_pos"] = json!([is.min.x, is.min.y]);
    }
    if size.is_some() && is.size() != was.size() {
        frame["window_size"] = json!([is.width(), is.height()]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two side by side, the second higher up.
    fn two() -> Monitors {
        let of = |x, y, width, height| Rect::from_min_size(Pos2::new(x, y), vec2(width, height));
        Monitors(vec![of(0.0, 0.0, 1920.0, 1080.0), of(1920.0, -200.0, 1280.0, 1024.0)])
    }

    fn window(x: f32, y: f32, width: f32, height: f32) -> Rect {
        Rect::from_min_size(Pos2::new(x, y), vec2(width, height))
    }

    #[test]
    fn a_window_off_every_monitor_comes_back_to_the_nearest() {
        for (was, is) in [
            (window(100.0, 100.0, 800.0, 600.0), window(100.0, 100.0, 800.0, 600.0)),
            // over both, and partly outside: its title is there
            (window(1800.0, 500.0, 800.0, 900.0), window(1800.0, 500.0, 800.0, 900.0)),
            (window(-5000.0, 100.0, 800.0, 600.0), window(0.0, 100.0, 800.0, 600.0)),
            (window(9000.0, 9000.0, 800.0, 600.0), window(2400.0, 224.0, 800.0, 600.0)),
            // its title above the screen
            (window(100.0, -300.0, 800.0, 600.0), window(100.0, 0.0, 800.0, 600.0)),
            (window(-9000.0, 0.0, 5000.0, 4000.0), window(0.0, 0.0, 1920.0, 1080.0)),
        ] {
            assert_eq!(two().brought_back(was), is, "{was:?}");
        }
        let far = window(-5000.0, 100.0, 800.0, 600.0);
        assert_eq!(Monitors::default().brought_back(far), far, "no monitor is known");
    }

    #[test]
    fn the_windows_of_a_layout_come_back() {
        let slot = |alone: bool| json!({ "frame": { "placement": { "viewport": 1, "alone": alone }, "window_pos": [-9000.0, 10.0] } });
        let of = |rect: Value, slots: Value| {
            json!({
                "windows": [{ "project": "/a.wwt", "rect": rect }, { "project": "/b.wwt" }],
                "shell": { "desks": { "": { "timeline": { "widgets": { "slots": slots } } } } },
            })
        };
        let mut arrangement = of(json!([-9000.0, 10.0, 800.0, 600.0]), json!([slot(true), slot(false)]));
        bring_back(&mut arrangement, &two());
        let mut alone = slot(true);
        alone["frame"]["window_pos"] = json!([0.0, 10.0]);
        // one that floats is in its own window, not on the desktop
        assert_eq!(arrangement, of(json!([0.0, 10.0, 800.0, 600.0]), json!([alone, slot(false)])));
    }
}

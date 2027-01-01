//! Set up of a camera: its size and rate, a fixed exposure, and whether it keeps its rate in dim light.

use crate::words;
use egui::{ComboBox, DragValue, Ui};
use sw_api::sw_camera_api::{CameraInputOwned, CameraSetUp, CameraSize};
use ve_theme::props::{Checkbox, PropertyRow};
use ve_theme::{ActionButton, Tip, UiExt as _};
use ww_si::{Micros, Nanos};

/// A millisecond, in which an exposure is typed.
const TYPED_IN: Nanos<u32> = Nanos::new(1_000_000);
/// The exposure a fixed one starts at: sharp for what moves at a walk, in the light of a room.
const FIRST: Nanos<u64> = Nanos::new(10_000_000);
/// The shortest exposure that can be typed; the camera has bounds of its own, and says them.
const TYPED_MIN: Micros<u32> = Micros::new(50);
/// The longest one.
const TYPED_MAX: Micros<u32> = Micros::new(1_000_000);

/// Why a control waits for the camera's answer.
const NOT_ASKED: &str = "The camera was not asked yet: Ask for its sizes opens it for a moment";
/// Why a fixed exposure is off.
const NO_EXPOSURE: &str = "This camera takes no fixed exposure";
/// Why the rate cannot be kept.
const NO_KEEPING: &str = "This camera cannot be told to keep its frame rate";
/// What the first choice of a list means.
const BY_ITSELF: &str = "By itself";

/// What the person asked for in Set up.
pub(crate) enum Chosen {
    /// This set-up from the next opening on.
    SetUp(CameraSetUp),
    /// The sizes the camera has.
    Offers,
}

/// What is typed as the exposure, until the field is left.
pub(crate) type Typed = Option<f64>;

/// Draws the set-up of `camera`; what the person asked for. With `off` nothing changes, for that reason.
pub(crate) fn set_up(ui: &mut Ui, camera: &CameraInputOwned, off: Option<&str>, typed: &mut Typed) -> Option<Chosen> {
    let mut chosen = camera.set_up;
    if camera.offers.is_empty() {
        let tip = "Opens the camera for a moment and reads the sizes and rates it has. Its light may come on; no picture is taken.";
        if ui.add(ActionButton::new("Ask for its sizes", tip).disabled_because(off)).clicked() {
            return Some(Chosen::Offers);
        }
    }
    let unasked = off.or(camera.offers.is_empty().then_some(NOT_ASKED));
    size(ui, camera, &mut chosen, unasked);
    rate(ui, camera, &mut chosen, unasked);
    exposure(ui, (camera, off), &mut chosen, typed);
    let keeps_off = off.or(match camera.takes_rate_kept {
        Some(true) => None,
        Some(false) => Some(NO_KEEPING),
        None => Some(NOT_ASKED),
    });
    let tip = "In dim light many cameras take fewer frames a second. With this on the rate stays and the picture gets darker.";
    ui.add(
        Checkbox::new(&mut chosen.keeps_rate, "Keep the frame rate")
            .tooltip(tip)
            .disabled_because(keeps_off),
    );
    let delay = "The light was seen up to 100 ms earlier; this camera's delay is not measured.";
    Tip::new("Delay")
        .text("How much later than the light a frame's time is. A flash that the signals see too shows it.")
        .show(ui.muted_label(delay));
    (chosen != camera.set_up).then_some(Chosen::SetUp(chosen))
}

/// The size of the picture.
fn size(ui: &mut Ui, camera: &CameraInputOwned, chosen: &mut CameraSetUp, off: Option<&str>) {
    let text = |size: Option<CameraSize>| size.map_or_else(|| BY_ITSELF.to_owned(), |size| format!("{} × {}", size.width, size.height));
    let mut sizes: Vec<CameraSize> = camera.offers.iter().map(|offer| CameraSize { width: offer.width, height: offer.height }).collect();
    sizes.dedup();
    PropertyRow::new("Size, px").tooltip("Width and height of the picture").inline().show(ui, |ui| {
        let list = ui.add_enabled_ui(off.is_none(), |ui| {
            ComboBox::from_id_salt("camera.size").selected_text(text(chosen.size)).show_ui(ui, |ui| {
                ui.selectable_value(&mut chosen.size, None, BY_ITSELF);
                for size in sizes {
                    ui.selectable_value(&mut chosen.size, Some(size), text(Some(size)));
                }
            })
        });
        Tip::new("Size")
            .text("By itself takes 1920 × 1080, or the nearest the camera has. It counts from the next opening.")
            .off_because(off)
            .show(list.response);
    });
}

/// The frames a second, of those the camera has at the size chosen.
fn rate(ui: &mut Ui, camera: &CameraInputOwned, chosen: &mut CameraSetUp, off: Option<&str>) {
    let is_of_size = |width: u32, height: u32| chosen.size.is_none_or(|size| (size.width, size.height) == (width, height));
    let of_size = camera.offers.iter().filter(|offer| is_of_size(offer.width, offer.height));
    let mut rates: Vec<u32> = of_size.flat_map(|offer| offer.rates.iter().copied()).collect();
    rates.sort_unstable_by_key(|rate| core::cmp::Reverse(*rate));
    rates.dedup();
    let text = |rate: Option<u32>| rate.map_or_else(|| BY_ITSELF.to_owned(), words::rate);
    PropertyRow::new("Frames a second")
        .tooltip("How often the camera takes a picture")
        .inline()
        .show(ui, |ui| {
            let list = ui.add_enabled_ui(off.is_none(), |ui| {
                ComboBox::from_id_salt("camera.rate").selected_text(text(chosen.rate)).show_ui(ui, |ui| {
                    ui.selectable_value(&mut chosen.rate, None, BY_ITSELF);
                    for rate in rates {
                        ui.selectable_value(&mut chosen.rate, Some(rate), text(Some(rate)));
                    }
                })
            });
            Tip::new("Frames a second")
                .text("By itself takes 30, or the nearest the camera has at this size.")
                .off_because(off)
                .show(list.response);
        });
}

/// `time` as an exposure is typed.
fn as_typed(time: Micros<u32>) -> f64 {
    f64::from(time.get()) / 1e3
}

/// The switch of a fixed exposure and its time, which counts once its field is left.
fn exposure(ui: &mut Ui, (camera, off): (&CameraInputOwned, Option<&str>), chosen: &mut CameraSetUp, typed: &mut Typed) {
    let off = off.or(match camera.takes_exposure {
        Some(true) => None,
        Some(false) => Some(NO_EXPOSURE),
        None => Some(NOT_ASKED),
    });
    ui.horizontal(|ui| {
        let mut is_fixed = chosen.exposure.is_some();
        let tip = "Each picture collects light for the same time, so a flash looks alike in every frame. Off, the camera picks it.";
        let fixed = ui.add(Checkbox::new(&mut is_fixed, "Fixed exposure").tooltip(tip).disabled_because(off));
        if fixed.changed() {
            chosen.exposure = is_fixed.then_some(FIRST);
            *typed = None;
        }
        let Some(now) = camera.set_up.exposure.filter(|_| is_fixed) else {
            return;
        };
        let mut ms = typed.unwrap_or(now.get() as f64 / f64::from(TYPED_IN.get()));
        let field = ui.add_enabled(
            off.is_none(),
            DragValue::new(&mut ms).range(as_typed(TYPED_MIN)..=as_typed(TYPED_MAX)).speed(0.1).suffix(" ms"),
        );
        if field.changed() {
            *typed = Some(ms);
        }
        if (field.lost_focus() || field.drag_stopped())
            && let Some(ms) = typed.take()
        {
            // TYPED_MAX bounds it well within u64
            chosen.exposure = Some(Nanos::new((ms * f64::from(TYPED_IN.get())).round() as u64));
        }
        Tip::new("Exposure")
            .text("How long each picture collects light, in milliseconds. The camera takes its nearest step.")
            .off_because(off)
            .show(field);
    });
}

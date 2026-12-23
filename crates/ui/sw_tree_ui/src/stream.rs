//! Streams: Watch and Stop for a stream from the device, with the arguments of a stream function and the result of
//! opening it, and for a property a host observes; the items watched below the row, the latest first and the earlier
//! under a fold; Send for a sink.

use crate::level::Draw;
use crate::property::Action;
use crate::request::Ask;
use crate::state::{Last, Op, Values};
use crate::watching::LIVE_MAX;
use crate::{label, method, outcome, property};
use egui::{Button, Id, Ui, WidgetType};
use exact_units::format::{Decimals, Field, SignPlace};
use sw_tree::{Flow, Form, Path, RATE_WINDOW, Watch};
use ve_dash::{Reading, Readout};
use ve_theme::segments::{Segment, SegmentSize, Segments, picture};
use ve_theme::{Tip, Tokens, Tone, UiExt as _};
use ww_self::{ApiBundleOwned, ApiItemKindOwned, ApiItemOwned, ArgumentOwned, TypeOwned};

/// How many items came: whole, never negative, with room for hundreds of thousands.
const ITEMS: Field = Field::live(Decimals::Places(0)).sign(SignPlace::WhenNegative).room(7);
/// How many items come a second: tenths, with room for thousands.
const RATE: Field = Field::live(Decimals::Places(1)).sign(SignPlace::WhenNegative).room(7);

/// The arguments of a stream function and the type its opening answers.
pub(crate) type Call<'a> = (&'a [ArgumentOwned], Option<&'a TypeOwned>);

/// Watch or Stop for the stream `item` at `path`; a stream function's `call` adds its arguments and the result.
pub(crate) fn watch(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, call: Option<Call<'_>>, id: Id) {
    let model = draw.model;
    let values = draw.settings.values;
    let named = label::named(path, model);
    let place = draw.places.entry(path);
    let mut form = None;
    if let Some((args, return_ty)) = call {
        let filled = place.form.get_or_insert_with(|| Form::of_args(args, model).map_err(|error| error.to_string()));
        method::signature(ui, filled, (args, return_ty), model, id, &named);
        form = Some((filled, args));
    }
    let unfilled = form.as_ref().is_some_and(|(filled, _)| filled.is_err());
    let args = match &form {
        Some((Ok(filled), args)) => filled.encode(args, model),
        Some((Err(_), _)) | None => Ok(Vec::new()),
    };
    let about = format!("Open {} and show its items as they come; at most {LIVE_MAX} streams at once", item.ident);
    if switch(draw, ui, path, &about, unfilled.then_some("The arguments cannot be filled in")) {
        match args {
            Ok(args) => draw.asks.push(Ask::Watch { path: path.clone(), args }),
            Err(error) => {
                let refused = Last::refused(Op::Call, format!("The arguments are not valid: {error}"));
                draw.places.entry(path).last = Some(refused);
            }
        }
    }
    let place = draw.places.entry(path);
    if let (Some(last), Some((_, return_ty))) = (&place.last, call) {
        outcome::last(ui, last, return_ty, model, values);
    }
}

/// Watch or Stop for the property `item` at `path`, which a host observes.
pub(crate) fn observe(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path) {
    let about = format!("Show {} now and at each change; at most {LIVE_MAX} streams at once", item.ident);
    if switch(draw, ui, path, &about, None) {
        draw.asks.push(Ask::Observe(path.clone()));
    }
}

/// Stop for what is watched at `path`, else Watch, `about` what it shows; Watch is disabled for the reason `why`.
/// True once Watch is clicked.
fn switch(draw: &mut Draw<'_>, ui: &mut Ui, path: &Path, about: &str, why: Option<&'static str>) -> bool {
    let named = label::named(path, draw.model);
    if draw.lives.is_live(path) {
        let about = format!("Stop watching {named}; the device sends no more of it");
        let stop = Tip::new("Stop").text(about).show(ui.button("Stop"));
        label::name(&stop, WidgetType::Button, &format!("Stop {named}"));
        if stop.clicked() {
            draw.asks.push(Ask::Stop(path.clone()));
        }
        return false;
    }
    let full = draw.lives.len() >= LIVE_MAX;
    let blocked = draw.places.blocked(path);
    let why = blocked.or_else(|| full.then_some("As many streams as may be are watched; stop one first")).or(why);
    let start = ui.add_enabled(why.is_none(), Button::new("Watch"));
    let start = Tip::new("Watch").text(about).off_because(why).show(start);
    label::name(&start, WidgetType::Button, &format!("Watch {named}"));
    start.clicked()
}

/// Send for the sink `item` at `path`, of items of type `ty`, with an editor of the item.
pub(crate) fn sink(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, ty: &TypeOwned, id: Id) {
    let model = draw.model;
    let values = draw.settings.values;
    let blocked = draw.places.blocked(path);
    let named = label::named(path, model);
    let place = draw.places.entry(path);
    let about = format!("Send this item to {} on the device", item.ident);
    let action = Action {
        op: Op::Send,
        text: "Send",
        about: &about,
        why: blocked,
        named: &named,
    };
    if let Some(bytes) = property::value_form(ui, place, ty, model, id, &action) {
        draw.asks.push(Ask::Request { path: path.clone(), op: Op::Send, bytes });
    }
    if let Some(last) = &place.last {
        outcome::last(ui, last, None, model, values);
    }
}

/// The type of each item of the stream `item` as a request by path gives it: an entry of a batch for a batched
/// stream, the value of a property. `None` for a stream the model gives no such type.
fn item_type(item: &ApiItemOwned, model: &ApiBundleOwned) -> Option<TypeOwned> {
    if let ApiItemKindOwned::Property { ty, .. } = &item.kind {
        return Some(ty.clone());
    }
    item.kind.as_stream_fn()?.path_item_ty(model).ok()
}

/// Below the row of the stream or property `item` at `path`: where its watch stands and the items it brought.
pub(crate) fn items(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, id: Id) {
    let named = label::named(path, draw.model);
    let Some(watch) = draw.places.get_mut(path).and_then(|place| place.watch.as_mut()) else {
        return;
    };
    let model = draw.model;
    let ty = item_type(item, model);
    let ty = ty.as_ref();
    let values = draw.settings.values;
    ui.indent(id.with("items"), |ui| {
        ui.horizontal(|ui| {
            flow(ui, watch);
            counts(ui, watch, &named);
            controls(ui, watch, &named);
        });
        let mut kept = watch.items().rev();
        if let Some(latest) = kept.next() {
            shown(ui, latest, ty, model, values);
        }
        let earlier = kept.len();
        if earlier > 0 {
            ve_basics::fold_rest(ui, id.with("earlier"), format!("{earlier} earlier"), |ui| {
                for bytes in kept {
                    shown(ui, bytes, ty, model, values);
                }
            });
        }
    });
}

/// One item of a stream.
fn shown(ui: &mut Ui, bytes: &[u8], ty: Option<&TypeOwned>, model: &ApiBundleOwned, values: Values) {
    match ty {
        Some(ty) => outcome::answer(ui, bytes, Some(ty), model, values, Op::Read),
        None => {
            Tip::new("Item")
                .text("An item of a type the model doesn't describe, as its bytes")
                .show(ui.monospace(sw_tree::value::hex(bytes)));
        }
    }
}

/// How many items of the stream `named` came, how fast, and how many were lost.
fn counts(ui: &mut Ui, watch: &Watch, named: &str) {
    let muted = Tokens::of_ui(ui).colors.text_muted;
    let name = format!("Items of {named}");
    let seen = Readout::new(&name, Reading::plain(ITEMS, Some(watch.seen().get()), "items")).color(muted);
    Tip::new("Items")
        .text("Items that came since the watch began or was cleared; the latest of them are kept")
        .show(ui.add(seen));
    let name = format!("Rate of {named}");
    let rate = Readout::new(&name, Reading::plain(RATE, watch.per_second(), "/s")).color(muted);
    let window = RATE_WINDOW.get() / 1_000;
    Tip::new("Rate").text(format!("Items per second over the last {window} s")).show(ui.add(rate));
    let lost = watch.lost().get();
    if lost > 0 {
        let about = "Items the device or the view fell behind on; they were counted but never shown";
        ui.badge(&format!("{lost} lost"), Tone::Warn, about);
    }
}

/// A segment of a stream's controls.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Control {
    /// Holds the items shown.
    Pause,
    /// Forgets the items shown.
    Clear,
}

/// Pause and Clear of the items shown for the stream `named`.
fn controls(ui: &mut Ui, watch: &mut Watch, named: &str) {
    let paused = watch.is_paused();
    let about = if paused {
        "Show the items as they come again"
    } else {
        "Hold the items shown; the stream stays open and its items are still counted"
    };
    let over = !watch.is_live() && !paused;
    let pause = Segment::text("Pause", about)
        .with_picture(picture::PAUSE)
        .named(format!("Pause {named}"))
        .off_because(over.then_some("No items come any more: the stream is not open"));
    let clear = Segment::text("Clear", "Forget the items shown and the counts; the stream stays open").named(format!("Clear {named}"));
    let out = Segments::new(("tree.stream", named))
        .size(SegmentSize::Small)
        .toggles([(Control::Pause, pause, paused)])
        .actions([(Control::Clear, clear)])
        .show(ui);
    match out.picked {
        Some(Control::Pause) if paused => watch.resume(),
        Some(Control::Pause) => watch.pause(),
        Some(Control::Clear) => watch.clear(),
        None => {}
    }
}

/// Where the watch stands, as a badge.
fn flow(ui: &mut Ui, watch: &Watch) {
    let (text, tone, about) = match watch.flow() {
        Flow::Opening => ("opening", Tone::Neutral, "The stream is being opened".to_owned()),
        Flow::Open => ("open", Tone::Good, "Items may still come".to_owned()),
        Flow::Ended => ("ended", Tone::Neutral, "The device closed the stream".to_owned()),
        Flow::Stopped => ("stopped", Tone::Off, "Watching was stopped".to_owned()),
        Flow::Failed(why) => ("failed", Tone::Crit, format!("The stream failed: {why}")),
    };
    ui.badge(text, tone, about);
}

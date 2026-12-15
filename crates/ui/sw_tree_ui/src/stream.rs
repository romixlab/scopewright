//! Streams: Watch and Stop for a stream from the device, with the arguments of a stream function and the result of
//! opening it; the items watched below the row, the latest first and the earlier under a fold; Send for a sink.

use crate::level::Draw;
use crate::property::Action;
use crate::request::Ask;
use crate::state::{Last, Op, Values};
use crate::watching::LIVE_MAX;
use crate::{label, method, outcome, property};
use egui::{Button, Id, Ui, WidgetType};
use sw_tree::{Flow, Form, Path, Watch};
use ve_theme::{Tone, UiExt as _};
use ww_self::{ApiBundleOwned, ApiItemOwned, ArgumentOwned, TypeOwned};

/// The arguments of a stream function and the type its opening answers.
pub(crate) type Call<'a> = (&'a [ArgumentOwned], Option<&'a TypeOwned>);

/// Watch or Stop for the stream `item` at `path`; a stream function's `call` adds its arguments and the result.
pub(crate) fn watch(draw: &mut Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, call: Option<Call<'_>>, id: Id) {
    let model = draw.model;
    let values = draw.settings.values;
    let blocked = draw.places.blocked(path);
    let live = draw.lives.is_live(path);
    let full = draw.lives.len() >= LIVE_MAX;
    let named = label::named(path, model);
    let place = draw.places.entry(path);
    let mut form = None;
    if let Some((args, return_ty)) = call {
        let filled = place.form.get_or_insert_with(|| Form::of_args(args, model).map_err(|error| error.to_string()));
        method::signature(ui, filled, (args, return_ty), model, id, &named);
        form = Some((filled, args));
    }
    if live {
        let stop = ui.button("Stop").on_hover_text(format!("Stop watching {}; the stream closes", item.ident));
        label::name(&stop, WidgetType::Button, &format!("Stop {named}"));
        if stop.clicked() {
            draw.asks.push(Ask::Stop(path.clone()));
        }
    } else {
        let unfilled = form.as_ref().is_some_and(|(filled, _)| filled.is_err());
        let why = blocked
            .or_else(|| full.then_some("As many streams as may be are watched; stop one first"))
            .or_else(|| unfilled.then_some("The arguments cannot be filled in"));
        let start = ui.add_enabled(why.is_none(), Button::new("Watch"));
        let about = format!("Open {} and show its items as they come; at most {LIVE_MAX} streams at once", item.ident);
        let start = start.on_hover_text(about).on_disabled_hover_text(why.unwrap_or_default());
        label::name(&start, WidgetType::Button, &format!("Watch {named}"));
        if start.clicked() {
            let args = match &form {
                Some((Ok(filled), args)) => filled.encode(args, model),
                Some((Err(_), _)) | None => Ok(Vec::new()),
            };
            match args {
                Ok(args) => draw.asks.push(Ask::Watch { path: path.clone(), args }),
                Err(error) => place.last = Some(Last::refused(Op::Call, format!("The arguments are not valid: {error}"))),
            }
        }
    }
    if let (Some(last), Some((_, return_ty))) = (&place.last, call) {
        outcome::last(ui, last, return_ty, model, values);
    }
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
/// stream. `None` for a stream the model gives no such type.
fn item_type(item: &ApiItemOwned, model: &ApiBundleOwned) -> Option<TypeOwned> {
    item.kind.as_stream_fn()?.path_item_ty(model).ok()
}

/// Below the row of the stream `item` at `path`: where its watch stands and the items it brought.
pub(crate) fn items(draw: &Draw<'_>, ui: &mut Ui, item: &ApiItemOwned, path: &Path, id: Id) {
    let Some(watch) = draw.places.get(path).and_then(|place| place.watch.as_ref()) else {
        return;
    };
    let model = draw.model;
    let ty = item_type(item, model);
    let ty = ty.as_ref();
    let values = draw.settings.values;
    ui.indent(id.with("items"), |ui| {
        ui.horizontal(|ui| {
            flow(ui, watch);
            let seen = watch.seen().get();
            ui.muted_label(format!("{seen} items"))
                .on_hover_text("Items that came since the watch began; the latest of them are kept");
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
            ui.monospace(sw_tree::value::hex(bytes))
                .on_hover_text("An item of a type the model doesn't describe, as its bytes");
        }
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

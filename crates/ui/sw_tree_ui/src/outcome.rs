//! What came of a request: a spinner while it waits, then the answer as a value in green, an error of the API's
//! own in orange, a failure in red; the answer's bytes in hex on hover.

use crate::state::{Answer, Last, Op, Values};
use egui::Ui;
use sw_tree::value;
use ve_theme::UiExt as _;
use ww_self::{ApiBundleOwned, TypeOwned};

/// Draws "=" and the last request's outcome; `ty` is the type a call or a read answers.
pub(crate) fn last(ui: &mut Ui, last: &Last, ty: Option<&TypeOwned>, model: &ApiBundleOwned, values: Values) {
    ui.label("=");
    match &last.answer {
        Answer::Waiting => {
            ui.spinner().on_hover_text("Waiting for the device's answer");
        }
        Answer::Asking(_) => {
            let warn = ui.tokens().colors.warn;
            ui.colored_label(warn, "asks first").on_hover_text("It runs once you answer the question below");
        }
        Answer::Failed(why) => {
            let crit = ui.tokens().colors.crit;
            ui.colored_label(crit, why).on_hover_text("The request failed: the device did not answer it");
        }
        Answer::Bytes(bytes) => {
            let ty = match last.op {
                Op::Call | Op::Read => ty,
                Op::Write | Op::Send => None,
            };
            answer(ui, bytes, ty, model, values, last.op);
        }
    }
}

/// The `bytes` of an answer of type `ty` as text: `op` says what was done for an answer of no type.
pub(crate) fn answer(ui: &mut Ui, bytes: &[u8], ty: Option<&TypeOwned>, model: &ApiBundleOwned, values: Values, op: Op) {
    let tokens = ui.tokens();
    let hex = value::hex(bytes);
    match value::show(bytes, ty, model, values.style()) {
        Ok(shown) => {
            let (color, about) = if shown.user_error {
                (tokens.colors.warn, "The device answered with an error of its API")
            } else {
                (tokens.colors.good, "The device's answer")
            };
            let text = if ty.is_none() { op.done().to_owned() } else { shown.text };
            ui.colored_label(color, text).on_hover_ui(|ui| {
                ui.label(about);
                ui.monospace(format!("Bytes: {hex}"));
            });
        }
        Err(error) => {
            let about = format!("The answer is no value of its type. Bytes: {hex}");
            ui.colored_label(tokens.colors.crit, error.to_string()).on_hover_text(about);
        }
    }
}

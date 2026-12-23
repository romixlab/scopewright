//! What came of a request: a spinner while it waits, then the answer as a value in green, an error of the API's
//! own in orange, a failure in red; the answer's bytes in hex on hover.

use crate::state::{Answer, Last, Op, Values};
use egui::Ui;
use sw_tree::value::{self, Shown, ValueError};
use ve_theme::{Tip, UiExt as _};
use ww_self::{ApiBundleOwned, TypeOwned};

/// Draws "=" and the last request's outcome; `ty` is the type a call or a read answers, or the error a
/// write is refused with.
pub(crate) fn last(ui: &mut Ui, last: &Last, ty: Option<&TypeOwned>, model: &ApiBundleOwned, values: Values) {
    ui.label("=");
    match &last.answer {
        Answer::Waiting => {
            Tip::new("Waiting").text("Waiting for the device's answer").show(ui.spinner());
        }
        Answer::Asking(_) => {
            let warn = ui.tokens().colors.warn;
            Tip::new("Asks first")
                .text("It runs once you answer the question below")
                .show(ui.colored_label(warn, "asks first"));
        }
        Answer::Failed(why) => {
            let crit = ui.tokens().colors.crit;
            Tip::new("Failed")
                .text("The request failed: the device did not answer it")
                .show(ui.colored_label(crit, why));
        }
        Answer::Bytes(bytes) => {
            let ty = match last.op {
                Op::Call | Op::Read => ty,
                Op::Write | Op::Send => None,
            };
            answer(ui, bytes, ty, model, values, last.op);
        }
        Answer::Refused(bytes) => {
            let shown = value::refused(bytes, ty, model, values.style());
            colored(ui, bytes, shown);
        }
    }
}

/// The `bytes` of an answer of type `ty` as text: `op` says what was done for an answer of no type.
pub(crate) fn answer(ui: &mut Ui, bytes: &[u8], ty: Option<&TypeOwned>, model: &ApiBundleOwned, values: Values, op: Op) {
    let shown = value::show(bytes, ty, model, values.style()).map(|shown| match ty {
        Some(_) => shown,
        None => Shown { text: op.done().to_owned(), ..shown },
    });
    colored(ui, bytes, shown);
}

/// What the `bytes` of an answer are as text, `shown`, or why they are no value.
fn colored(ui: &mut Ui, bytes: &[u8], shown: Result<Shown, ValueError>) {
    let tokens = ui.tokens();
    let hex = value::hex(bytes);
    match shown {
        Ok(shown) => {
            let (color, about) = if shown.user_error {
                (tokens.colors.warn, "The device answered with an error of its API")
            } else {
                (tokens.colors.good, "The device's answer")
            };
            Tip::new("Answer")
                .text(about)
                .foot(Some(format!("Bytes: {hex}")))
                .show(ui.colored_label(color, shown.text));
        }
        Err(error) => {
            let about = format!("The answer is no value of its type. Bytes: {hex}");
            Tip::new("Answer").text(about).show(ui.colored_label(tokens.colors.crit, error.to_string()));
        }
    }
}

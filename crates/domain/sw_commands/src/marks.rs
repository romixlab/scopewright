//! What the command API leaves in the app's own log (PLAT-15): the gate's rulings, held calls, device calls.
//!
//! A call's arguments are never logged: they can hold data of the person's. The path, the outcome and the time are.

use crate::MountError;
use logweaver_marks::{ArgKind, Callsite, Field, Span, Text};
use sw_actors::{Ruling, head};
use sw_api_types::SessionSpan;
use sw_session::TapeError;
use wire_weaver::call::Error;

/// Longest path in a mark, in bytes: it shares a mark's 128 bytes of arguments with the other fields.
const PATH_HEAD_MAX: usize = 96;

/// The field of [GATE_CHECK] that holds the ruling, known only at its end.
const RULING: u8 = 1;

/// One check of a call by the gate, from reading the call to the ruling.
static GATE_CHECK: Callsite = Callsite::span("gate.check")
    .with_fields(&[Field::new("path", ArgKind::Str), Field::new("ruling", ArgKind::Str)])
    .at(module_path!(), file!(), line!());

/// Opens the span of a check of the call at `path`.
pub(crate) fn gate_check(path: &str) -> Span {
    let mut check = logweaver_marks::span(&GATE_CHECK);
    check.str(0, head(path, PATH_HEAD_MAX));
    check
}

/// Notes `ruling` on its check.
pub(crate) fn ruled(check: &mut Span, ruling: &Ruling) {
    let name = match ruling {
        Ruling::Allow { .. } => "allow",
        Ruling::Refuse { .. } => "refuse",
        Ruling::Held { .. } => "hold",
    };
    check.str(RULING, name);
}

/// The call at `path` waited `waited` for a person, until it was `outcome`.
// TODO(PLAT-16): make this a span once logweaver's spans can be held across an await
pub(crate) fn held(outcome: &'static str, waited: SessionSpan, path: &str) {
    logweaver_marks::info!(
        name: "call.held",
        "{path} {outcome} after {waited_ns} ns",
        outcome: str = outcome,
        waited_ns: i64 = waited.get(),
        path: str = head(path, PATH_HEAD_MAX)
    );
}

/// A device answered the call at `path` after `took`, with `error` when it failed.
// TODO(PLAT-16): make this a span once logweaver's spans can be held across an await
pub(crate) fn device_call(error: Option<&Error>, took: SessionSpan, path: &str) {
    logweaver_marks::info!(
        name: "device.call",
        "{path} answered after {took_ns} ns, ok: {ok}",
        ok: bool = error.is_none(),
        took_ns: i64 = took.get(),
        path: str = head(path, PATH_HEAD_MAX)
    );
    if let Some(error) = error {
        logweaver_marks::warn!(
            name: "device.error",
            "a device call failed: {error}",
            error: str = Text::format(format_args!("{error}")).as_str()
        );
    }
}

/// An act is missing on the Who track because of `error`.
pub(crate) fn unrecorded(error: &TapeError) {
    logweaver_marks::warn!(
        name: "tape.unrecorded",
        "an act is not on the tape: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// An open device is not mounted under its role because of `error`.
pub(crate) fn not_mounted(error: &MountError) {
    logweaver_marks::warn!(
        name: "device.not_mounted",
        "an open device has no mount: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

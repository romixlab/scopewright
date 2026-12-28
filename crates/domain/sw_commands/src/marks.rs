//! What the command API leaves in the app's own log (PLAT-15): the gate's rulings, held calls, device calls.
//!
//! A call's arguments are never logged: they can hold data of the person's. The path, the outcome and the time are.

pub(crate) use sw_session_host::logged::project_failed;

use logweaver_marks::{ArgKind, AsyncSpan, Callsite, Field, Span, Text, kind};
#[cfg(not(target_arch = "wasm32"))]
use sw_actors::PathRefused;
use sw_actors::{Ruling, head};
use sw_session::TapeError;
use sw_session_host::mounts::MountError;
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

/// A call held for a person, from the gate's ruling to the hold's end. A guard dropped before an end (the caller
/// gave the call up) is recorded as dropped (PLAT-16).
static CALL_HELD: Callsite = Callsite::span("call.held")
    .with_fields(&[Field::new("path", ArgKind::Str), Field::new("outcome", ArgKind::Str)])
    .at(module_path!(), file!(), line!());

/// Opens the span of a call at `path` held for a person's answer.
pub(crate) fn held(path: &str) -> AsyncSpan {
    let path = head(path, PATH_HEAD_MAX);
    logweaver_marks::async_span_with(&CALL_HELD, |held| {
        held.str(0, path);
    })
}

/// Ends `held` with `outcome`.
pub(crate) fn held_ended(mut held: AsyncSpan, outcome: &'static str) {
    held.field::<kind::Str, _>("outcome", outcome);
    held.end();
}

/// A call on its way to a device, from the request to its answer. A guard dropped before an end (the call was
/// cancelled) is recorded as dropped (PLAT-16).
static DEVICE_CALL: Callsite = Callsite::span("device.call")
    .with_fields(&[Field::new("path", ArgKind::Str), Field::new("ok", ArgKind::Bool)])
    .at(module_path!(), file!(), line!());

/// Opens the span of a call at `path` sent to a device.
pub(crate) fn device_call(path: &str) -> AsyncSpan {
    let path = head(path, PATH_HEAD_MAX);
    logweaver_marks::async_span_with(&DEVICE_CALL, |call| {
        call.str(0, path);
    })
}

/// Ends `call` with `error` when the device's answer failed.
pub(crate) fn device_call_ended(mut call: AsyncSpan, error: Option<&Error>) {
    call.field::<kind::Bool, _>("ok", &error.is_none());
    call.end();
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
        "an item is not on the tape: {error}",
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

/// A sound file did not open as a tape (FILE-2): `what` says which step failed, `error` why.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sound_failed(what: &'static str, error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "sound.failed",
        "{what}: {error}",
        what: str = what,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// A sound file was read, but not all of it: what is `missing`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sound_incomplete(missing: &str) {
    logweaver_marks::warn!(
        name: "sound.incomplete",
        "a sound file was read, but {missing}",
        missing: str = missing
    );
}

/// `what` of the demo went wrong (PLAT-60, PLAT-10), because of `error`: "a scene was not written".
pub(crate) fn demo_failed(what: &str, error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "demo.failed",
        "the demo: {what}: {error}",
        what: str = what,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// An export left no file (FILE-15), because of `why`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn export_failed(why: &str) {
    logweaver_marks::warn!(name: "export.failed", "an export wrote no file: {why}", why: str = head(why, PATH_HEAD_MAX));
}

/// A file to take into a project's data did not open, because of `error`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn import_failed(error: &std::io::Error) {
    logweaver_marks::warn!(
        name: "import.failed",
        "a file to import did not open: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// An agent's or a tool's path of a project or a sound file was refused, because of `refused`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn path_refused(refused: &PathRefused) {
    logweaver_marks::info!(
        name: "project.path_refused",
        "a file path was refused: {refused}",
        refused: str = Text::format(format_args!("{refused}")).as_str()
    );
}

/// The scratch folder of an untitled project stays, because of `error`.
pub(crate) fn scratch_kept(error: &std::io::Error) {
    logweaver_marks::warn!(
        name: "project.scratch_kept",
        "the folder of an untitled project stays: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// A project's folder of pieces, joined into one file (PLAT-54), stays aside under a hidden name, because of `error`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pieces_kept(error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "project.pieces_kept",
        "the folder of pieces of a project joined into one file stays: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// A project's folder of pieces was joined into one file under its name (PLAT-54).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn pieces_joined() {
    logweaver_marks::info!(name: "project.pieces_joined", "a project's folder of pieces was joined into one file");
}

/// A session's store holds `memory_max` bytes in RAM and has no disk to spill to: its recording stops (PLAT-8).
pub(crate) fn memory_full(memory_max: u64) {
    logweaver_marks::warn!(
        name: "session.memory_full",
        "a session holds {memory_max} bytes in RAM, its most: the recording stops",
        memory_max: u64 = memory_max
    );
}

/// A session's store holds `memory_max` bytes in RAM and drops its oldest pieces from now on (PLAT-39).
pub(crate) fn memory_dropping(memory_max: u64) {
    logweaver_marks::warn!(
        name: "session.memory_dropping",
        "a session holds {memory_max} bytes in RAM, its most: its oldest data leaves RAM",
        memory_max: u64 = memory_max
    );
}

/// A session's data in RAM moved to the untitled folder, as `note` says (PLAT-8).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn spilled(note: &sw_session_api::SpillNote) {
    use sw_session_api::SpillWhy;
    let why = match note.why {
        SpillWhy::Size { spill_bytes } => Text::format(format_args!("past session.spill_bytes {}", spill_bytes.get())),
        SpillWhy::Idle { spill_idle } => Text::format(format_args!("unsaved for session.spill_idle {} s", spill_idle.get())),
        SpillWhy::Asked => Text::format(format_args!("asked by session.project.spill")),
        SpillWhy::Opened => Text::format(format_args!("a file opened into it")),
        SpillWhy::Compared => Text::format(format_args!("a comparison attached it")),
        SpillWhy::Copied => Text::format(format_args!("a span saved from it did not fit its RAM")),
        SpillWhy::Unknown(_) => Text::format(format_args!("a reason this build does not name")),
    };
    logweaver_marks::info!(
        name: "session.spilled",
        "a session's {in_memory} bytes in RAM moved to the untitled folder: {why}",
        in_memory: u64 = note.in_memory.get(),
        why: str = why.as_str()
    );
}

/// A spilled untitled project at `path` is removed at start, because of `why`: it is empty, or past
/// `session.untitled_keep_days` (PLAT-20).
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn untitled_removed(why: &'static str, path: &str) {
    logweaver_marks::info!(
        name: "project.untitled_removed",
        "a spilled untitled project is removed, {why}: {path}",
        why: str = why,
        path: str = head(path, PATH_HEAD_MAX)
    );
}

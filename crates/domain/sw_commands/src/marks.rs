//! What the command API leaves in the app's own log (PLAT-15): the gate's rulings, held calls, device calls.
//!
//! A call's arguments are never logged: they can hold data of the person's. The path, the outcome and the time are.

use crate::devices::MountError;
use logweaver_marks::{ArgKind, AsyncSpan, Callsite, Field, Span, Text, kind};
#[cfg(not(target_arch = "wasm32"))]
use sw_actors::PathRefused;
use sw_actors::{Ruling, head};
use sw_devices::StreamsError;
use sw_session::TapeError;
use wire_weaver::call::Error;
use ww_si::Count;
use ww_si::units::Item;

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

/// A file of the project could not be `what`, because of `error`.
pub(crate) fn project_failed(what: &'static str, error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "project.failed",
        "a project file could not be {what}: {error}",
        what: str = what,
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

/// `what` of the demo went wrong (PLAT-60, PLAT-10), because of `error`: "a scene was not written".
pub(crate) fn demo_failed(what: &str, error: &dyn core::error::Error) {
    logweaver_marks::warn!(
        name: "demo.failed",
        "the demo: {what}: {error}",
        what: str = what,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// What is remembered of the devices was not read from its file (REC-22), because of `error`: they take the defaults.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn devices_not_read(error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "sources.not_read",
        "how the sources are recorded was not read: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// What is remembered of a device holds until the app closes and no longer (REC-22), because of `error`.
pub(crate) fn device_not_kept(error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "sources.not_kept",
        "a device's settings hold until the app closes, not kept: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The take of the sound card's input under `role` placed no run on a tape (DEV-19), because of `error`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn sound_not_placed(role: &str, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "record.sound_not_placed",
        "the take of {role} is on no tape: {error}",
        role: str = role,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The take of the sound card's input under `role` failed because of `error`: its tape gets what came before (DEV-19).
#[cfg(not(target_arch = "wasm32"))]
// spirit-level: allow(near-duplicate-fns) the name and the text of a mark are literals of its macro
pub(crate) fn sound_ended_early(role: &str, error: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "record.sound_ended_early",
        "the take of {role} ended early, what came before is kept: {error}",
        role: str = role,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// An export left no file (FILE-15), because of `why`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn export_failed(why: &str) {
    logweaver_marks::warn!(name: "export.failed", "an export wrote no file: {why}", why: str = head(why, PATH_HEAD_MAX));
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

/// The streams of the device under `role` are not listed because of `error`.
pub(crate) fn no_streams(role: &str, error: &StreamsError) {
    logweaver_marks::warn!(
        name: "device.no_streams",
        "the streams of {role} are not listed: {error}",
        role: str = role,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// `count` observable properties of the device under `role` are not among its sources: there are too many.
pub(crate) fn properties_left_out(role: &str, count: Count<Item, u64>) {
    logweaver_marks::warn!(
        name: "device.properties_left_out",
        "{count} observable properties of {role} are not listed, it has too many",
        count: u64 = count.get(),
        role: str = role
    );
}

/// The take of `card` is on other tracks than the one before, because of `error`.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn tracks_apart(card: &str, error: &eventfull_audio_record::RecordError) {
    logweaver_marks::warn!(
        name: "record.tracks_apart",
        "{card} does not go on with its tracks: {error}",
        card: str = head(card, PATH_HEAD_MAX),
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The stream `stream` of the device under `role` is left out of a recording of every source because of `error`.
pub(crate) fn not_opened(role: &str, stream: &str, error: &wire_weaver::call::Error) {
    logweaver_marks::warn!(
        name: "record.not_opened",
        "{role} {stream} is not recorded: {error}",
        role: str = role,
        stream: str = head(stream, PATH_HEAD_MAX),
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The device under `role` did not tell its time because of `error`: its items are placed at their arrival.
pub(crate) fn no_clock(role: &str, error: &sw_devices::ClockError) {
    logweaver_marks::warn!(
        name: "record.no_clock",
        "{role} is recorded at arrival times: {error}",
        role: str = role,
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// A track could not be read because of `error`.
pub(crate) fn not_read(error: &sw_capture::eventfull_store::StoreError) {
    logweaver_marks::warn!(
        name: "capture.not_read",
        "a track could not be read: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// A recording did not start because of `error`; its causes follow it.
pub(crate) fn not_recorded(error: &TapeError) {
    let cause = core::error::Error::source(error).map_or_else(String::new, ToString::to_string);
    logweaver_marks::warn!(
        name: "record.not_started",
        "the recording did not start: {error}: {cause}",
        error: str = Text::format(format_args!("{error}")).as_str(),
        cause: str = Text::format(format_args!("{cause}")).as_str()
    );
}

/// The session does not tell when its sources change, because of `error`.
pub(crate) fn sources_not_followed(error: &std::io::Error) {
    logweaver_marks::warn!(
        name: "sources.not_followed",
        "a change of the sources is not told: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The session does not tell when the sources of the new `role` change: its follower did not start or is gone.
pub(crate) fn not_followed(role: &str) {
    logweaver_marks::warn!(name: "sources.role_not_followed", "a change of the sources of {role} is not told", role: str = role);
}

/// Decoders run in the app, since `why` keeps them from a process of their own (DEC-1).
pub(crate) fn decodes_in_app(why: &str) {
    logweaver_marks::warn!(
        name: "decoder.in_app",
        "decoders run in the app, where a hanging one cannot be stopped: {why}",
        why: str = head(why, PATH_HEAD_MAX)
    );
}

/// The API of a device in a run does not hold together because of `error`: its items are told as bytes.
pub(crate) fn api_not_read(error: &sw_devices::StreamsError) {
    logweaver_marks::warn!(
        name: "capture.api_not_read",
        "the API of a recorded device does not hold together: {error}",
        error: str = Text::format(format_args!("{error}")).as_str()
    );
}

/// The API a run carries does not decode because of `error`: the items it describes are told as bytes.
pub(crate) fn bundle_not_read(error: &wire_weaver::shrink_wrap::Error) {
    logweaver_marks::warn!(
        name: "capture.bundle_not_read",
        "an API a run carries does not decode: {error}",
        error: str = Text::format(format_args!("{error:?}")).as_str()
    );
}

/// A script of a project that closes, or of the app as it quits, did not end within its time.
pub(crate) fn scripts_late() {
    logweaver_marks::warn!(name: "script.late", "a script did not end in time, its project goes without it");
}

/// The project of a script closed, and what it switched on at `path` stays on.
pub(crate) fn stays_on(path: &str) {
    logweaver_marks::warn!(name: "script.stays_on", "a script left it on: {path}", path: str = head(path, PATH_HEAD_MAX));
}

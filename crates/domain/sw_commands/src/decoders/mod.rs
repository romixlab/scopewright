//! The decoders a project keeps attached (DEC-12): written down as a person or an agent attaches one, attached again when the
//! project opens, and followed when an edit is taken back or done again.

pub(crate) mod can_open;
pub(crate) mod dbc;

use crate::edits::{self, Args, edit_in};
use crate::process::Process;
use crate::state::Session;
use crate::working::{PROJECT_CLOSED, within};
use std::sync::Arc;
use sw_api_types::{ActorId, DataPathOwned, SourceRefOwned};
use sw_attach::{Again, Asked, At, Decoded, Differs, Made, SessionHost, Texts};
use sw_items::attached_decoder::AttachedDecoderOwned;
use sw_recording::sources::streaming;
use sw_session_api::{Attached, AttachmentId, ChangeKind, DecoderParamsOwned, LineWireOwned, NOTICE_MAX, SessionError};
use sw_session_host::calls::{connection, cut};
use sw_session_host::host::blocking;
use sw_session_host::recorders::source_ref;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What a session command answers.
type Reply<T> = Result<T, CallError<SessionError>>;

/// The name of the work that attaches decoders again.
const TASK: &str = "sw-decoders-again";

/// Most decoders left out that a notice names; the log names them all.
const NAMED_MAX: usize = 3;

/// `session` as the decoders attached in it see it.
pub(crate) fn host_of(session: &Arc<Session>) -> Arc<dyn SessionHost> {
    Arc::clone(session) as Arc<dyn SessionHost>
}

/// Attaches `decoder`, with its parameters, to `inputs` in the project of the caller of `cx`.
pub(crate) async fn attach_in(
    process: &Arc<Process>,
    cx: &CallContext,
    (decoder, params): (Decoded, Option<DecoderParamsOwned>),
    (inputs, lines): (Vec<SourceRefOwned>, Vec<LineWireOwned>),
) -> Reply<Attached> {
    let actor = process.actors.me(connection(cx)).map_err(|e| Error::denied(e.to_string()))?.id;
    let devices = streaming(&**process, cx).await;
    let live = devices
        .iter()
        .flat_map(|device| device.streams.iter().map(|stream| source_ref(&device.role, stream)));
    let asked = Asked { decoder, inputs, lines, params, live: live.collect() };
    let of = process.fixed(cx)?;
    let (key, session) = &of;
    let texts: Arc<dyn Texts> = process.scripts.clone();
    let at = At {
        session: &host_of(session),
        id: session.id,
        texts: &texts,
        closed: &|| (session.key() != *key).then_some(PROJECT_CLOSED),
    };
    within(&of, sw_attach::attach(&process.decoders, at, (actor, asked))).await
}

/// As [attach_in], and has the project keep the decoder as an edit of the caller (DEC-12). One it cannot keep is detached again.
pub(crate) async fn attach_kept(
    process: &Arc<Process>,
    cx: &CallContext,
    decoder: (Decoded, Option<DecoderParamsOwned>),
    inputs: (Vec<SourceRefOwned>, Vec<LineWireOwned>),
) -> Reply<Attached> {
    let attached = attach_in(process, cx, decoder, inputs).await?;
    let session = process.session(cx)?;
    if let Err(refused) = keep(process, cx, (&session, attached.attachment)) {
        sw_attach::detach(&process.decoders, &host_of(&session), attached.attachment).await?;
        return Err(refused);
    }
    Ok(attached)
}

/// Has the project of `session` keep the decoder `id` that the caller of `cx` attached, with those it reads from: one edit of
/// theirs. A project that another process writes keeps nothing.
pub(crate) fn keep(process: &Process, cx: &CallContext, (session, id): (&Arc<Session>, AttachmentId)) -> Reply<()> {
    if session.read_only() {
        return Ok(());
    }
    let host = host_of(session);
    let kept = process.decoders.to_keep(&host, id);
    let who = session.who(cx)?;
    let made = session.edit_as(&who, |tapes, by| tapes.keep_decoders(by, &kept));
    if let Some(entry) = made.map_err(|error| edits::answer(&error, Args::FIRST))? {
        session.note(ChangeKind::Entry(entry));
    }
    process.decoders.note_kept(&host, &numbers(&kept));
    Ok(())
}

/// Has the project of `session` keep the decoder `id` that the app attached to a file by itself: nobody's edit.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn keep_by_itself(decoders: &sw_attach::Decoders, session: &Arc<Session>, id: AttachmentId) {
    if session.read_only() {
        return;
    }
    let host = host_of(session);
    let kept = decoders.to_keep(&host, id);
    let written = session.tapes().keep_decoders_as_app(&kept);
    match written {
        Ok(()) => decoders.note_kept(&host, &numbers(&kept)),
        Err(error) => crate::marks::project_failed("written with a decoder attached", &error),
    }
}

fn numbers(of: &[AttachedDecoderOwned]) -> Vec<u32> {
    of.iter().map(|one| one.number).collect()
}

/// Has the project of `session` keep the decoder `id` no longer, as an edit of the caller of `cx`; whether it kept it.
pub(crate) fn forget(session: &Session, cx: &CallContext, id: AttachmentId) -> Reply<bool> {
    if !session.tapes().decoders_kept().decoders.contains_key(&id.0) {
        return Ok(false);
    }
    edit_in(session, cx, Args::FIRST, |tapes, by| tapes.forget_decoder(by, id.0))?;
    Ok(true)
}

/// Attaches the decoders that the project just opened in `session` keeps, for `actor`; what to tell of those left out. Nothing
/// is decoded, and no script starts that waits for its first Run. Reads the store: not for a thread that serves calls.
pub(crate) fn opened(process: &Process, session: &Arc<Session>, actor: ActorId) -> Option<String> {
    let kept = session.tapes().decoders_kept();
    let mut left_out: Vec<String> = kept.left_out.iter().map(|(_, why)| format!("one: {why}")).collect();
    let decoders: Vec<_> = kept.decoders.into_values().map(|(_, one)| one).collect();
    if !decoders.is_empty() {
        left_out.extend(attach_again((process, session), (actor, true), decoders));
    }
    left_out.iter().for_each(|one| not_attached(one));
    words(&left_out)
}

/// Has the decoders attached in `session` follow an edit of `actor` that took one back or did it again.
pub(crate) async fn follow(process: &Arc<Process>, session: &Arc<Session>, actor: ActorId) {
    let host = host_of(session);
    let kept = session.tapes().decoders_kept().decoders.into_values().map(|(_, one)| one).collect();
    let Differs { gone, missing, changed } = process.decoders.differ(&host, kept);
    for id in gone {
        if let Err(error) = sw_attach::detach(&process.decoders, &host, id).await {
            not_attached(&error);
        }
    }
    if missing.is_empty() && changed.is_empty() {
        return;
    }
    let (process, held) = (Arc::clone(process), Arc::clone(session));
    let work = move || {
        let host = host_of(&held);
        let mut left_out = Vec::new();
        for one in &changed {
            let sw_items::attached_decoder::KeptDecoderOwned::File { file, lanes } = &one.decoder else {
                continue;
            };
            match made(&held, file, lanes.iter().map(|lane| lane.as_str().to_owned()).collect()) {
                Ok(made) => process.decoders.change(&host, one, &made),
                Err(why) => left_out.push(format!("decoder-{}: {why}", one.number)),
            }
        }
        left_out.extend(attach_again((&*process, &held), (actor, false), missing));
        left_out
    };
    match blocking(&*session.tasks, TASK, work).await {
        Ok(left_out) => left_out.iter().for_each(|one| not_attached(one)),
        Err(error) => not_attached(&error),
    }
}

/// Attaches `kept` again in `session` for `actor`, as the project opens or not; those left out, each with the reason.
fn attach_again(
    (process, session): (&Process, &Arc<Session>),
    (actor, is_opening): (ActorId, bool),
    kept: Vec<AttachedDecoderOwned>,
) -> Vec<String> {
    let host: Arc<dyn SessionHost> = host_of(session);
    let texts: Arc<dyn Texts> = process.scripts.clone();
    let again = Again {
        session: &host,
        id: session.id,
        texts: &texts,
        actor,
        make: &|file, lanes| made(session, file, lanes),
        is_opening,
    };
    let left_out = sw_attach::attach_again(&process.decoders, &again, kept);
    left_out.into_iter().map(|(number, why)| format!("decoder-{number}: {why}")).collect()
}

/// The decoder that `file` of the project of `session` makes, each of `lanes` on a track of its own.
fn made(session: &Arc<Session>, file: &str, lanes: Vec<String>) -> Result<Made, String> {
    let path = MaxLen::new(file.to_owned()).map_err(|_long| "its path is too long".to_owned())?;
    dbc::made_now(session, &DataPathOwned(path), lanes).map_err(|error| can_open::why(&error))
}

/// `left_out` in one line for the person, the first of them by name; none when all are attached.
fn words(left_out: &[String]) -> Option<String> {
    let more = left_out.len().saturating_sub(NAMED_MAX);
    let named = left_out.iter().take(NAMED_MAX).map(String::as_str).collect::<Vec<_>>().join("; ");
    let words = match more {
        0 => format!("Decoders of the project left out: {named}"),
        more => format!("Decoders of the project left out, {more} more in the app's log: {named}"),
    };
    (!left_out.is_empty()).then(|| cut(&words, NOTICE_MAX).to_owned())
}

/// Decoders that a project keeps are not attached because of `why`.
pub(crate) fn not_attached(why: &dyn core::fmt::Display) {
    logweaver_marks::warn!(
        name: "decoder.not_attached_again",
        "decoders that the project keeps are not attached: {why}",
        why: str = logweaver_marks::Text::format(format_args!("{why}")).as_str()
    );
}

#[cfg(test)]
mod tests {
    use super::words;

    #[test]
    fn a_long_list_of_those_left_out_is_cut() {
        assert_eq!(words(&[]), None);
        let one = |number: u32| format!("decoder-{number}: it cannot be read");
        let few = words(&[one(1)]).expect("one is left out");
        assert_eq!(few, "Decoders of the project left out: decoder-1: it cannot be read");
        let many: Vec<_> = (1..=9).map(one).collect();
        let told = words(&many).expect("many are left out");
        assert!(told.starts_with("Decoders of the project left out, 6 more in the app's log: decoder-1:"), "{told}");
        assert!(!told.contains("decoder-4"), "{told}");
    }
}

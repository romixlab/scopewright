//! The decoders attached to the sources of each session (DEC-1): attaching, detaching, and their tracks as sources.
//!
//! Each attachment has a task ([super::decoding]) that ends once its entry here is dropped, and then drops what it made.

use super::decoding::{self, Following, Plan, TASK, Turn};
use crate::calls::{cut, invalid};
use crate::host::blocking;
use crate::lock::locked;
use crate::marks;
use crate::session::Reply;
use crate::state::Session;
use futures_channel::oneshot;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::{ActorId, LimitError, LookupError, RoleOwned, SourceRefOwned};
use sw_decode::{DecodeError, DecoderKind, Host, Recipe, Source, find_inputs, sources_of};
use sw_jobs::Ended;
use sw_session_api::{
    Attached, AttachmentId, ChangeKind, DecoderParamsOwned, JOBS_MAX, SOURCE_NAME_MAX, SessionError, SourceInfoOwned, SourceKind,
};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// Most decoders attached in the app at once: each may run a process of its own.
const ATTACHMENTS_MAX: usize = 32;

/// The decoders of the process.
#[derive(Default)]
pub(crate) struct Decoders {
    host: Arc<Host>,
    /// Those attached, of every open session.
    attached: Mutex<Vec<Entry>>,
    /// The number of the last attachment.
    last: AtomicU32,
    /// Whether the log says already that they run in the app, as no worker process does.
    in_app_told: AtomicBool,
}

/// A decoder attached; its task ends once this is dropped.
struct Entry {
    id: AttachmentId,
    session: Weak<Session>,
    kind: Arc<DecoderKind>,
    /// Dropped to end the task.
    stop: oneshot::Sender<()>,
    /// Told once the task ended and its tracks are dropped.
    ended: oneshot::Receiver<Result<(), String>>,
}

/// What `session.sources.attach_decoder` asks for.
pub(super) struct Asked {
    pub(super) decoder: MaxLen<String, 64>,
    pub(super) inputs: Vec<SourceRefOwned>,
    pub(super) params: DecoderParamsOwned,
    /// The sources connected now.
    pub(super) live: Vec<SourceRefOwned>,
}

/// The role under which the tracks of attachment `id` are sources.
fn role(id: AttachmentId) -> String {
    format!("decoder-{}", id.0)
}

/// The decoder `asked` names, once its parameters and the number of its inputs are right.
fn kind_of(asked: &Asked) -> Reply<Arc<DecoderKind>> {
    let kind = sw_decode::decoder(&asked.decoder).ok_or(CallError::Api(SessionError::UnknownDecoder))?;
    if kind.params().hash != asked.params.type_hash {
        return Err(CallError::Api(SessionError::WrongParams));
    }
    if asked.inputs.len() != kind.about.inputs.len() {
        return Err(invalid(1, "the decoder takes one source for each of its inputs"));
    }
    Ok(kind)
}

/// Makes the decoder of `recipe` once to see that it can be; the log says the first time that no worker runs it.
async fn try_out(decoders: &Decoders, session: &Session, recipe: Recipe) -> Reply<()> {
    let in_app = blocking(&*session.tasks, TASK, move || recipe.check()).await?.map_err(refusal)?;
    if let Some(why) = in_app
        && !decoders.in_app_told.swap(true, Ordering::Relaxed)
    {
        marks::decodes_in_app(&why);
    }
    Ok(())
}

/// Attaches the decoder `asked` names in `session` for `actor`.
pub(super) async fn attach(decoders: &Decoders, session: &Arc<Session>, (actor, asked): (ActorId, Asked)) -> Reply<Attached> {
    let kind = kind_of(&asked)?;
    let id = AttachmentId(decoders.last.fetch_add(1, Ordering::Relaxed).wrapping_add(1));
    let recipe = Recipe {
        kind: Arc::clone(&kind),
        params: asked.params.bytes.into_inner(),
        host: Arc::clone(&decoders.host),
        name: role(id),
    };
    try_out(decoders, session, recipe.clone()).await?;
    let sources: Vec<Source> = asked.inputs.iter().map(source).collect();
    let live: Vec<Source> = asked.live.iter().map(source).collect();
    let held = Arc::clone(session);
    let checked = Arc::clone(&kind);
    let (sources, known) = blocking(&*session.tasks, TASK, move || {
        let known = check_sources(&held, &checked, (&sources, &live));
        (sources, known)
    })
    .await?;
    known?;
    if !decoders.has_room() {
        return Err(too_many(ATTACHMENTS_MAX));
    }
    let following = Following::new(session, Plan { recipe, sources, actor });
    let held = Arc::clone(session);
    let (following, first) = blocking(&*session.tasks, TASK, move || {
        let first = following.next_turn(&held);
        (following, first)
    })
    .await?;
    begin((decoders, session), (id, kind), (following, first.or(Err(too_many(JOBS_MAX)))?))
}

impl Decoders {
    /// Forgets the attachments of sessions that ended; whether one more may be made.
    fn has_room(&self) -> bool {
        let mut attached = locked(&self.attached);
        attached.retain(|entry| entry.session.strong_count() > 0);
        attached.len() < ATTACHMENTS_MAX
    }
}

/// Starts the task of attachment `id` of decoder `kind`, on the run `first` when one is stored.
fn begin(
    (decoders, session): (&Decoders, &Arc<Session>),
    (id, kind): (AttachmentId, Arc<DecoderKind>),
    (following, first): (Following, Option<Turn>),
) -> Reply<Attached> {
    let job = first.as_ref().map(Turn::job);
    let (stop, stopped) = oneshot::channel();
    let (done, ended) = oneshot::channel();
    if let Err(error) = session.tasks.spawn(TASK, Box::pin(decoding::follow(following, first, (stopped, done)))) {
        if let Some(job) = job {
            session.work.jobs().end(job, Ended::Failed("no task started"));
        }
        return Err(Error::unavailable(format!("the decoder did not start: {error}")).into());
    }
    locked(&decoders.attached).push(Entry { id, session: Arc::downgrade(session), kind, stop, ended });
    session.note(ChangeKind::Sources);
    session.note(ChangeKind::Jobs);
    Ok(Attached { attachment: id, job })
}

/// Detaches `id` from `session` and waits until its tracks are dropped.
pub(super) async fn detach(decoders: &Decoders, session: &Arc<Session>, id: AttachmentId) -> Reply<()> {
    let entry = {
        let mut attached = locked(&decoders.attached);
        let at = attached.iter().position(|entry| entry.id == id && is_of(entry, session));
        attached.remove(at.ok_or(CallError::Api(SessionError::UnknownJob))?)
    };
    drop(entry.stop);
    let ended = entry.ended.await;
    session.note(ChangeKind::Sources);
    session.note(ChangeKind::Jobs);
    match ended {
        Ok(Err(error)) => Err(Error::internal(error).into()),
        // a task gone without a word went with its store
        Ok(Ok(())) | Err(oneshot::Canceled) => Ok(()),
    }
}

/// The outputs of the decoders attached in `session`, then what its tapes hold of devices, but for the sources `listed`
/// already; `max` at most.
pub(super) fn sources((decoders, session): (&Decoders, &Arc<Session>), listed: &[SourceInfoOwned], max: usize) -> Vec<SourceInfoOwned> {
    let decoded: Vec<_> = locked(&decoders.attached)
        .iter()
        .filter(|entry| is_of(entry, session))
        .map(|entry| (entry.id, Arc::clone(&entry.kind)))
        .collect();
    let outputs = decoded.into_iter().flat_map(|(id, kind)| {
        let named = |port: &sw_decode::Port| {
            let source = Source { role: role(id), path: port.name.clone().into_owned() };
            info(&source, &format!("{} {}", kind.about.name, port.name), SourceKind::Decoded)
        };
        kind.about.outputs.iter().filter_map(named).collect::<Vec<_>>()
    });
    let mut all: Vec<SourceInfoOwned> = outputs.take(max).collect();
    for stored in stored(session) {
        let known = |info: &SourceInfoOwned| source(&info.source) == stored;
        if all.len() < max
            && !listed.iter().chain(&all).any(known)
            && let Some(info) = info(&stored, &format!("{} {}", stored.role, stored.path), SourceKind::Tape)
        {
            all.push(info);
        }
    }
    all
}

/// The sources of the devices' tracks on the tapes of `session`; a run that does not read has none.
fn stored(session: &Session) -> Vec<Source> {
    let (captures, runs) = decoding::runs(session);
    runs.into_iter()
        .flat_map(|run| {
            sources_of(&captures, run).unwrap_or_else(|error| {
                marks::project_failed("read for its sources", &error);
                Vec::new()
            })
        })
        .collect()
}

/// `source` as `session.sources.list` lists it: not live, as a recording cannot take it.
fn info(source: &Source, name: &str, kind: SourceKind) -> Option<SourceInfoOwned> {
    Some(SourceInfoOwned {
        source: SourceRefOwned {
            role: RoleOwned(MaxLen::new(source.role.clone()).ok()?),
            path: MaxLen::new(source.path.clone()).ok()?,
        },
        name: MaxLen::new(cut(name, SOURCE_NAME_MAX).to_owned()).ok()?,
        kind,
        live: false,
        blocked: None,
        takes: None,
    })
}

fn is_of(entry: &Entry, session: &Arc<Session>) -> bool {
    core::ptr::eq(entry.session.as_ptr(), Arc::as_ptr(session))
}

fn source(of: &SourceRefOwned) -> Source {
    Source {
        role: of.role.0.as_str().to_owned(),
        path: of.path.as_str().to_owned(),
    }
}

/// Refuses a source that is neither `live` nor on a tape of `session`, and one whose track holds other items than its
/// input takes.
fn check_sources(session: &Session, kind: &DecoderKind, (sources, live): (&[Source], &[Source])) -> Reply<()> {
    let (captures, runs) = decoding::runs(session);
    for (port, source) in kind.about.inputs.iter().zip(sources) {
        let mut known = live.contains(source);
        let mut refused = None;
        for run in &runs {
            let one = (core::slice::from_ref(port), core::slice::from_ref(source));
            match find_inputs(&captures, *run, one) {
                Ok(found) => known |= found.is_some(),
                Err(error) => refused = Some(error),
            }
        }
        if !known {
            let unknown = CallError::Api(SessionError::Lookup { lookup: LookupError::UnknownSource });
            return Err(refused.map_or(unknown, refusal));
        }
    }
    Ok(())
}

/// The answer to an attachment that `error` stops before it begins.
fn refusal(error: DecodeError) -> CallError<SessionError> {
    match error {
        DecodeError::Engine(_) => CallError::Api(SessionError::WrongParams),
        DecodeError::WrongItems { .. } => invalid(1, &error.to_string()),
        DecodeError::ForeignItems { .. } => invalid(0, &error.to_string()),
        other => Error::internal(other.to_string()).into(),
    }
}

fn too_many(max: usize) -> CallError<SessionError> {
    CallError::Api(SessionError::Limit {
        limit: LimitError::TooMany { max: u32::try_from(max).unwrap_or(u32::MAX) },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_source_is_listed_as_one_no_recording_takes() {
        let bus = Source { role: "pw0".to_owned(), path: "i2c[0]".to_owned() };
        let listed = info(&bus, "pw0 i2c[0]", SourceKind::Tape).expect("a short role and path");
        assert_eq!(source(&listed.source), bus);
        assert_eq!((listed.name.as_str(), listed.kind, listed.live), ("pw0 i2c[0]", SourceKind::Tape, false));
    }

    #[test]
    fn a_source_whose_path_fits_no_reference_is_left_out() {
        let long = Source { role: "pw0".to_owned(), path: "x".repeat(1_000) };
        assert_eq!(info(&long, "long", SourceKind::Tape), None);
    }

    #[test]
    fn refused_parameters_and_items_are_told_apart() {
        let params = sw_decode::BadParams("no".to_owned());
        let refused = refusal(DecodeError::Engine(sw_decode::EngineError::Params(params)));
        assert!(matches!(refused, CallError::Api(SessionError::WrongParams)), "{refused:?}");
        let refused = refusal(DecodeError::WrongItems { port: "frames".to_owned() });
        assert!(matches!(refused, CallError::Common(_)), "{refused:?}");
    }
}

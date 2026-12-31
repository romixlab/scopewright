//! The decoders attached to the sources of each session (DEC-1): attaching, detaching, and their tracks as sources.
//!
//! Each attachment has a task ([super::decoding]) that ends once its entry here is dropped, and then drops what it made.

use crate::decoding::{self, Following, Plan, Shared, TASK, Turn};
use crate::host::{SessionHost, Texts};
use crate::logged;
use crate::scripted::Script;
use crate::unready::Unready;
use crate::wired::wires_of;
use futures_channel::oneshot;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::{ActorId, LookupError, RoleOwned, SessionId, SourceRefOwned};
use sw_decode::{
    Arrived, Counts, DecodeError, DecoderKind, Halt, Host, Place, Recipe, Source, Why, Wire, arrived, check_channels, find_inputs,
    lines_behind, ports_for, sources_of,
};
use sw_jobs::{Ended, Reply};
use sw_script_api::ScriptId;
use sw_session_api::{
    Attached, AttachmentId, ChangeKind, DecodeRate, DecoderParamsOwned, JOBS_MAX, LineWireOwned, SOURCE_NAME_MAX, SessionError,
    SourceInfoOwned, SourceKind,
};
use sw_session_host::calls::{cut, invalid, too_many};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// Most decoders attached in the app at once: each may run a process of its own.
const ATTACHMENTS_MAX: usize = 32;

/// The decoders of the process.
pub struct Decoders {
    /// What runs the decoders the app links.
    host: Arc<Host>,
    /// What runs the scripts and the decoders made from files: in the app, and with no limit to an answer, since a script ends by itself at its steps or
    /// when it is asked to. One slow on a busy PC is not taken for one that hangs.
    scripts: Arc<Host>,
    /// Those attached, of every open session.
    attached: Mutex<Vec<Entry>>,
    /// The number of the last attachment.
    last: AtomicU32,
    /// Whether the log says already that they run in the app, as no worker process does.
    in_app_told: AtomicBool,
}

impl Default for Decoders {
    fn default() -> Self {
        Self {
            host: Arc::default(),
            scripts: Arc::new(Host::new(Place::App, Millis::new(u32::MAX))),
            attached: Mutex::default(),
            last: AtomicU32::new(0),
            in_app_told: AtomicBool::new(false),
        }
    }
}

/// A decoder attached; its task ends once this is dropped.
struct Entry {
    id: AttachmentId,
    session: Weak<dyn SessionHost>,
    /// The script it is written as, when it is one.
    script: Option<ScriptId>,
    /// One for each input.
    sources: Vec<Source>,
    shared: Arc<Shared>,
    /// Dropped to end the task.
    stop: oneshot::Sender<()>,
    /// Told once the task ended and its tracks are dropped.
    ended: oneshot::Receiver<Result<(), String>>,
}

/// The decoder to attach.
pub enum Decoded {
    /// One the app links or a script of the project, by its id.
    Named(MaxLen<String, 64>),
    /// One made from a file of the project; it has no parameters and runs in the app, as no worker process has it. Attached
    /// again to the same sources, it takes the place of the one there.
    Made(Made),
}

/// A decoder made from a file.
#[derive(Clone)]
pub struct Made {
    /// The path of the file in the project.
    pub file: String,
    pub kind: Arc<DecoderKind>,
    /// A digest of all it was made of: two with the same one decode the same.
    pub digest: [u8; 8],
}

impl Decoded {
    /// Its id, for one that is looked up by it.
    fn id(&self) -> Option<&str> {
        match self {
            Self::Named(id) => Some(id.as_str()),
            Self::Made(_) => None,
        }
    }

    /// The one made from a file, if it is one.
    fn made(self) -> Option<Made> {
        match self {
            Self::Made(made) => Some(made),
            Self::Named(_) => None,
        }
    }
}

/// What `session.sources.attach_decoder`, `attach_lines` and `session.can.attach_dbc` ask for.
pub struct Asked {
    pub decoder: Decoded,
    pub inputs: Vec<SourceRefOwned>,
    /// The channel of one of `inputs` for each line, for a decoder of lines; empty for any other.
    pub lines: Vec<LineWireOwned>,
    /// Its parameters; one that is [Decoded::Made] takes none.
    pub params: Option<DecoderParamsOwned>,
    /// The sources connected now.
    pub live: Vec<SourceRefOwned>,
}

/// Where a decoder is attached: the session, and the project that the call is for.
pub struct At<'a> {
    pub session: &'a Arc<dyn SessionHost>,
    pub id: SessionId,
    pub texts: &'a Arc<dyn Texts>,
    /// Why nothing is attached any more, once the project closed.
    pub closed: &'a (dyn Fn() -> Option<&'static str> + Send + Sync),
}

/// The role under which the tracks of attachment `id` are sources, and the name of its jobs.
pub(crate) fn role(id: AttachmentId) -> String {
    format!("decoder-{}", id.0)
}

/// The decoder `asked` names, once its parameters and the number of its inputs are right; one written as a `script` is
/// compiled, and runs until `halt` is asked.
async fn kind_of(session: &dyn SessionHost, asked: &Asked, (script, halt): (Option<&Arc<Script>>, &Halt)) -> Reply<Arc<DecoderKind>> {
    let kind = if let Some(script) = script {
        let (script, halt) = (Arc::clone(script), halt.clone());
        Arc::new(blocking(&**session.tasks(), TASK, move || script.load(&halt)).await?.map_err(unready)?)
    } else {
        match &asked.decoder {
            Decoded::Named(id) => sw_decode::decoder(id).ok_or(CallError::Api(SessionError::UnknownDecoder))?,
            Decoded::Made(made) => Arc::clone(&made.kind),
        }
    };
    if asked.params.as_ref().is_some_and(|params| kind.params().hash != params.type_hash) {
        return Err(CallError::Api(SessionError::WrongParams));
    }
    // of a decoder of lines the wires are checked
    if kind.about.lines.is_empty() && asked.inputs.len() != kind.about.inputs.len() {
        return Err(invalid(1, "the decoder takes one source for each of its inputs"));
    }
    Ok(kind)
}

/// Makes the decoder of `recipe` once to see that it can be; the log says the first time that no worker runs it.
async fn try_out(decoders: &Decoders, session: &dyn SessionHost, recipe: Recipe) -> Reply<()> {
    let in_app = blocking(&**session.tasks(), TASK, move || recipe.check()).await?.map_err(refusal)?;
    if let Some(why) = in_app
        && !decoders.in_app_told.swap(true, Ordering::Relaxed)
    {
        logged::decodes_in_app(&why);
    }
    Ok(())
}

/// What tells the tracks of attachment `id` from those of others. One made from a file goes by the file and what it reads,
/// so its lanes are the same ones after a new start, and what it left in a saved project is found again.
fn name(id: AttachmentId, made: Option<&Made>, sources: &[Source]) -> String {
    let read = |source: &Source| format!("{} {}", source.role, source.path);
    let made_of = |made: &Made| format!("{} of {}", made.file, sources.iter().map(read).collect::<Vec<_>>().join(", "));
    made.map_or_else(|| role(id), made_of)
}

/// Attaches the decoder `asked` names in the session of `at` for `actor`. One made from a file that is attached to the same
/// sources already is changed to `asked` instead, and keeps its number.
///
/// # Errors
///
/// The decoder is unknown, its parameters or inputs do not fit, the app has no room for one more, or the project closed.
pub async fn attach(decoders: &Arc<Decoders>, at: At<'_>, (actor, asked): (ActorId, Asked)) -> Reply<Attached> {
    let session = at.session;
    let script = asked.decoder.id().and_then(|id| Script::of(at.texts, at.id, id)).map(Arc::new);
    let halt = Halt::default();
    let kind = kind_of(&**session, &asked, (script.as_ref(), &halt)).await?;
    let wires = wires_of(&kind.about, (&asked.inputs, &asked.lines)).map_err(refusal)?;
    let sources: Vec<Source> = asked.inputs.iter().map(source).collect();
    let made = asked.decoder.made();
    let id = AttachmentId(decoders.last.fetch_add(1, Ordering::Relaxed).wrapping_add(1));
    let runs_in_app = script.is_some() || made.is_some();
    let recipe = Recipe {
        kind: Arc::clone(&kind),
        params: asked.params.map(|params| params.bytes.into_inner()).unwrap_or_default(),
        host: Arc::clone(if runs_in_app { &decoders.scripts } else { &decoders.host }),
        name: name(id, made.as_ref(), &sources),
        wires: wires.clone(),
    };
    try_out(decoders, &**session, recipe.clone()).await?;
    let again = made.as_ref().and_then(|made| change(&locked(&decoders.attached), session, (made, &sources)));
    if let Some(attachment) = again {
        session.note(ChangeKind::Sources);
        return Ok(Attached { attachment, job: None });
    }
    let live: Vec<Source> = asked.live.iter().map(source).collect();
    let sources = known(session, (&kind, wires), (sources, live)).await?;
    if !decoders.has_room() {
        return Err(too_many(ATTACHMENTS_MAX));
    }
    let clock = Arc::clone(session.clock());
    let counts = Arc::new(Counts::new(Arc::new(move || Nanos::new(clock.now().raw()))));
    let shared = Arc::new(Shared::new(Arc::clone(&kind), made.as_ref(), (counts, halt)));
    let plan = Plan {
        id,
        recipe,
        sources,
        actor,
        script,
        made,
        shared,
        listed: Arc::downgrade(decoders),
    };
    let (following, first) = first_turn(session, plan).await?;
    begin((decoders, &at), following, first)
}

/// `sources`, once each is known to `session` or among those `live`, and fits its input of `kind`.
async fn known(
    session: &Arc<dyn SessionHost>,
    (kind, wires): (&Arc<DecoderKind>, Vec<Wire>),
    (sources, live): (Vec<Source>, Vec<Source>),
) -> Reply<Vec<Source>> {
    let (held, kind) = (Arc::clone(session), Arc::clone(kind));
    let check = move || check_sources(&*held, (&kind, &wires), (&sources, &live)).map(|()| sources);
    blocking(&**session.tasks(), TASK, check).await?
}

/// What follows `plan` in `session`, and the first run it decodes, when one is stored.
async fn first_turn(session: &Arc<dyn SessionHost>, plan: Plan) -> Reply<(Following, Option<Turn>)> {
    let following = Following::new(session, plan);
    let held = Arc::clone(session);
    let (following, first) = blocking(&**session.tasks(), TASK, move || {
        let first = following.next_turn(&*held);
        (following, first)
    })
    .await?;
    Ok((following, first.or(Err(too_many(JOBS_MAX)))?))
}

/// Changes the decoder among `attached` that is made from the file of `made` and reads `sources` in `session` to `made`; its
/// number, `None` when there is none.
fn change(attached: &[Entry], session: &Arc<dyn SessionHost>, (made, sources): (&Made, &[Source])) -> Option<AttachmentId> {
    let is_it = |entry: &&Entry| is_of(entry, session) && entry.sources == sources && entry.shared.is_made_of(&made.file);
    let entry = attached.iter().find(is_it)?;
    entry.shared.remake(made);
    Some(entry.id)
}

/// Attaches the decoder `id`, with its initial parameters, to the track `label` read from `file` in the session of `at`,
/// for `actor`. One attached to that already reads each later file of the same name as well: `None` then.
///
/// # Errors
///
/// As [attach].
pub async fn attach_to_file(
    decoders: &Arc<Decoders>,
    at: At<'_>,
    (actor, id): (ActorId, &str),
    (label, file): (&str, &str),
) -> Reply<Option<Attached>> {
    let of = sw_decode::file_source(label, file);
    let is_same = |entry: &Entry| is_of(entry, at.session) && entry.shared.kind().about.id == id && entry.sources == [of.clone()];
    if locked(&decoders.attached).iter().any(is_same) {
        return Ok(None);
    }
    let kind = sw_decode::decoder(id).ok_or(CallError::Api(SessionError::UnknownDecoder))?;
    let input = info(&of, label, SourceKind::Tape).ok_or_else(|| invalid(1, "the file has no name that a source can have"))?;
    let params = kind.params();
    let asked = Asked {
        decoder: Decoded::Named(MaxLen::new(id.to_owned()).map_err(|_| CallError::Api(SessionError::UnknownDecoder))?),
        inputs: vec![input.source],
        params: Some(DecoderParamsOwned {
            type_hash: params.hash,
            bytes: MaxLen::new(params.initial).map_err(|_| CallError::Api(SessionError::WrongParams))?,
        }),
        live: Vec::new(),
        lines: Vec::new(),
    };
    attach(decoders, at, (actor, asked)).await.map(Some)
}

impl Decoders {
    /// Forgets the attachments of sessions that ended; whether one more may be made.
    fn has_room(&self) -> bool {
        let mut attached = locked(&self.attached);
        attached.retain(|entry| entry.session.strong_count() > 0);
        attached.len() < ATTACHMENTS_MAX
    }

    /// Notes that `script` of `session` got another text, was run for the first time or is gone: a decoder attached that
    /// is written as it starts over with the new text, waits for a first Run, or is detached.
    pub fn text_changed(&self, session: &Arc<dyn SessionHost>, script: ScriptId) {
        let attached = locked(&self.attached);
        for entry in attached.iter().filter(|entry| entry.script == Some(script) && is_of(entry, session)) {
            entry.shared.halt.ask(Why::Changed);
        }
    }

    /// Lists `entry` of `session`. When another call attached the same decoder `made` from a file meanwhile, that one is
    /// changed instead: its number.
    fn list(&self, session: &Arc<dyn SessionHost>, entry: Entry, made: Option<&Made>) -> Option<AttachmentId> {
        let mut attached = locked(&self.attached);
        let there = made.and_then(|made| change(&attached, session, (made, &entry.sources)));
        if there.is_none() {
            attached.push(entry);
        }
        there
    }

    /// Takes the attachment `id`, whose task ends by itself, out of those attached.
    pub(super) fn forget(&self, id: AttachmentId) {
        locked(&self.attached).retain(|entry| entry.id != id);
    }
}

/// Starts the task of `following`, on the run `first` when one is stored. Refused once the project closed.
fn begin((decoders, at): (&Decoders, &At<'_>), following: Following, first: Option<Turn>) -> Reply<Attached> {
    let session = at.session;
    let job = first.as_ref().map(Turn::job);
    if let Some(why) = (at.closed)() {
        if let Some(job) = job {
            session.work().jobs().end(job, Ended::Failed(why));
        }
        return Err(Error::denied(why.to_owned()).into());
    }
    let plan = following.plan();
    let id = plan.id;
    let (stop, stopped) = oneshot::channel();
    let (done, ended) = oneshot::channel();
    let entry = Entry {
        id,
        session: Arc::downgrade(session),
        script: plan.script.as_ref().map(|script| script.id()),
        sources: plan.sources.clone(),
        shared: Arc::clone(&plan.shared),
        stop,
        ended,
    };
    // listed before the task starts: a script removed meanwhile takes its entry out
    if let Some(attachment) = decoders.list(session, entry, plan.made.as_ref()) {
        if let Some(job) = job {
            session.work().jobs().end(job, Ended::Cancelled);
        }
        session.note(ChangeKind::Jobs);
        return Ok(Attached { attachment, job: None });
    }
    if plan.script.as_ref().is_some_and(|script| !script.is_current()) {
        // its text changed before the entry was there to be told
        plan.shared.halt.ask(Why::Changed);
    }
    if let Err(error) = session.tasks().spawn(TASK, Box::pin(decoding::follow(following, first, (stopped, done)))) {
        decoders.forget(id);
        if let Some(job) = job {
            session.work().jobs().end(job, Ended::Failed("no task started"));
        }
        return Err(Error::unavailable(format!("the decoder did not start: {error}")).into());
    }
    session.note(ChangeKind::Sources);
    session.note(ChangeKind::Jobs);
    Ok(Attached { attachment: id, job })
}

/// Detaches `id` from `session` and waits until its tracks are dropped.
///
/// # Errors
///
/// There is no such attachment, or a track could not be dropped.
pub async fn detach(decoders: &Decoders, session: &Arc<dyn SessionHost>, id: AttachmentId) -> Reply<()> {
    let entry = {
        let mut attached = locked(&decoders.attached);
        let at = attached.iter().position(|entry| entry.id == id && is_of(entry, session));
        attached.remove(at.ok_or(CallError::Api(SessionError::UnknownJob))?)
    };
    // a script ends at its next step, also within an item
    entry.shared.halt.ask(Why::Detached);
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

/// How fast the decoder `id` attached in `session` decodes.
///
/// # Errors
///
/// There is no such attachment, or its inputs do not read.
pub async fn rate(decoders: &Decoders, session: &Arc<dyn SessionHost>, id: AttachmentId) -> Reply<DecodeRate> {
    let found = locked(&decoders.attached)
        .iter()
        .find(|entry| entry.id == id && is_of(entry, session))
        .map(|entry| (Arc::clone(&entry.shared), entry.sources.clone()));
    let (shared, sources) = found.ok_or(CallError::Api(SessionError::UnknownJob))?;
    let held = Arc::clone(session);
    let now = Nanos::new(session.clock().now().raw());
    let kind = shared.kind();
    let reach = (now, shared.counts.decoded_to());
    let arrived = blocking(&**session.tasks(), TASK, move || arrived_at(&*held, (&kind, &sources), reach)).await?;
    let rate = shared.counts.rate(&arrived.map_err(|error| Error::internal(error.to_string()))?);
    Ok(DecodeRate {
        decoded: rate.decoded,
        arrived: rate.arrived,
        behind: rate.behind,
        in_decoder: rate.in_decoder,
    })
}

/// What arrived at the inputs of `kind`, in the newest run of `session` that holds them all, and what of it waits:
/// `reach` is the session time now and how far it is decoded.
fn arrived_at(
    session: &dyn SessionHost,
    (kind, sources): (&DecoderKind, &[Source]),
    reach: (Nanos<i64>, Option<Nanos<i64>>),
) -> Result<Arrived, DecodeError> {
    let (captures, runs) = decoding::runs(session);
    let ports = ports_for(&kind.about, sources.len());
    let inputs = (&*ports, sources);
    let newest = runs
        .iter()
        .rev()
        // a run that does not read, or holds other items, is not one it decodes
        .find_map(|run| find_inputs(&captures, *run, inputs).ok().flatten().map(|tracks| (*run, tracks)));
    match newest {
        None => Ok(Arrived::default()),
        Some((run, tracks)) if kind.about.lines.is_empty() => arrived(&captures, (run, &tracks), reach),
        // levels are read as changes, so the bytes stored say nothing of what the decoder is fed
        Some((run, tracks)) => Ok(Arrived {
            behind: lines_behind(&captures, (run, &tracks), reach.1)?,
            ..Arrived::default()
        }),
    }
}

/// The outputs of the decoders attached in `session`, then what its tapes hold of devices, but for the sources `listed`
/// already; `max` at most.
#[must_use]
pub fn sources((decoders, session): (&Decoders, &Arc<dyn SessionHost>), listed: &[SourceInfoOwned], max: usize) -> Vec<SourceInfoOwned> {
    let decoded: Vec<_> = locked(&decoders.attached)
        .iter()
        .filter(|entry| is_of(entry, session))
        .map(|entry| (entry.id, Arc::clone(&entry.shared)))
        .collect();
    let outputs = decoded.into_iter().flat_map(|(id, shared)| {
        let kind = shared.kind();
        let named = |port: &sw_decode::Port| {
            let source = Source { role: role(id), path: port.name.clone().into_owned() };
            info(&source, &format!("{} {}", kind.about.name, port.name), SourceKind::Decoded)
        };
        kind.about.outputs.iter().filter_map(named).collect::<Vec<_>>()
    });
    let mut all: Vec<SourceInfoOwned> = outputs.take(max).collect();
    for stored in stored(&**session) {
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
fn stored(session: &dyn SessionHost) -> Vec<Source> {
    let (captures, runs) = decoding::runs(session);
    runs.into_iter()
        .flat_map(|run| {
            sources_of(&captures, run).unwrap_or_else(|error| {
                logged::project_failed("read for its sources", &error);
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

fn is_of(entry: &Entry, session: &Arc<dyn SessionHost>) -> bool {
    core::ptr::addr_eq(entry.session.as_ptr(), Arc::as_ptr(session))
}

fn source(of: &SourceRefOwned) -> Source {
    Source {
        role: of.role.0.as_str().to_owned(),
        path: of.path.as_str().to_owned(),
    }
}

/// Refuses a source that is neither `live` nor on a tape of `session`, and one whose track holds other items than its
/// input takes.
fn check_sources(session: &dyn SessionHost, (kind, wires): (&DecoderKind, &[Wire]), (sources, live): (&[Source], &[Source])) -> Reply<()> {
    let (captures, runs) = decoding::runs(session);
    let ports = ports_for(&kind.about, sources.len());
    for (port, source) in ports.iter().zip(sources) {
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
    // the newest recording of all the lanes tells which channels they have
    let inputs = (&*ports, sources);
    let newest = runs
        .iter()
        .rev()
        .find_map(|run| find_inputs(&captures, *run, inputs).ok().flatten().map(|tracks| (*run, tracks)));
    if let Some((run, tracks)) = newest.filter(|_| !wires.is_empty()) {
        check_channels(&captures, (run, &tracks), wires).map_err(refusal)?;
    }
    Ok(())
}

/// The answer to an attachment that `error` stops before it begins.
fn refusal(error: DecodeError) -> CallError<SessionError> {
    match error {
        DecodeError::Engine(_) => CallError::Api(SessionError::WrongParams),
        DecodeError::WrongItems { .. } | DecodeError::Wires(_) => invalid(1, &error.to_string()),
        DecodeError::ForeignItems { .. } => invalid(0, &error.to_string()),
        other => Error::internal(other.to_string()).into(),
    }
}

/// The answer to an attachment of a script that decodes nothing now.
fn unready(why: Unready) -> CallError<SessionError> {
    match why {
        Unready::Gone => CallError::Api(SessionError::UnknownDecoder),
        Unready::Waits | Unready::Old | Unready::NoLanguage => Error::unavailable(why.to_string()).into(),
        Unready::Faulty(why) | Unready::Failed(why) => invalid(0, &why),
    }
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

    #[test]
    fn a_script_that_decodes_nothing_says_why() {
        let gone = unready(Unready::Gone);
        assert!(matches!(gone, CallError::Api(SessionError::UnknownDecoder)), "{gone:?}");
        for why in [Unready::Waits, Unready::Old, Unready::NoLanguage] {
            let said = unready(why);
            assert!(matches!(said, CallError::Unavailable(_)), "{said:?}");
        }
        let faulty = unready(Unready::Faulty("line 3: no".to_owned()));
        assert!(matches!(faulty, CallError::Common(_)), "{faulty:?}");
    }
}

//! The decoders attached to the sources of each session (DEC-1): attaching and detaching.
//!
//! Each attachment has a task ([super::decoding]) that ends once its entry here is dropped, and then drops what it made.

use crate::chain::{self, Link, Origin};
use crate::decoding::{self, Following, Plan, Shared, TASK, Turn};
use crate::host::{SessionHost, Texts};
use crate::kept;
use crate::listed::{check_sources, info, source};
use crate::logged;
use crate::scripted::Script;
use crate::unready::Unready;
use crate::wired::wires_of;
use futures_channel::oneshot;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, Weak};
use sw_api_types::{ActorId, RunId, SessionId, SourceRefOwned};
use sw_decode::{Counts, DecodeError, DecoderKind, Halt, Host, Place, Recipe, Source, Why, Wire};
use sw_items::attached_decoder::AttachedDecoderOwned;
use sw_jobs::{Ended, Reply};
use sw_script_api::ScriptId;
use sw_session_api::{Attached, AttachmentId, ChangeKind, DecoderParamsOwned, JOBS_MAX, LineWireOwned, SessionError, SourceKind};
use sw_session_host::calls::{invalid, too_many};
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Millis, Nanos};

/// The start of the role of a decoder's outputs, before its number.
pub(crate) const ROLE: &str = "decoder-";

/// Most decoders attached in the app at once: each may run a process of its own.
pub(crate) const ATTACHMENTS_MAX: usize = 32;

/// The decoders of the process.
pub struct Decoders {
    /// What runs the decoders the app links.
    host: Arc<Host>,
    /// What runs the scripts and the decoders made from files: in the app, and with no limit to an answer, since a script ends by itself at its steps or
    /// when it is asked to. One slow on a busy PC is not taken for one that hangs.
    scripts: Arc<Host>,
    /// Those attached, of every open session.
    pub(crate) attached: Mutex<Vec<Entry>>,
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
pub(crate) struct Entry {
    pub(crate) id: AttachmentId,
    session: Weak<dyn SessionHost>,
    /// The script it is written as, when it is one.
    script: Option<ScriptId>,
    /// What its tracks say of who wrote them.
    name: String,
    /// One for each input.
    pub(crate) sources: Vec<Source>,
    pub(crate) origin: Origin,
    pub(crate) shared: Arc<Shared>,
    /// It as its project keeps it.
    pub(crate) kept: AttachedDecoderOwned,
    /// Whether its project keeps it.
    pub(crate) is_kept: bool,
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
    /// The values of it that have a lane of their own.
    pub lanes: Vec<String>,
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
    fn as_made(&self) -> Option<&Made> {
        match self {
            Self::Made(made) => Some(made),
            Self::Named(_) => None,
        }
    }

    /// As [Self::as_made], taken out.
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
    format!("{ROLE}{}", id.0)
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

/// The number of the next attachment: above those of the decoders whose outputs show in `session`, as a project keeps these.
async fn next_id(decoders: &Decoders, session: &Arc<dyn SessionHost>) -> Reply<AttachmentId> {
    let held = Arc::clone(session);
    let saved = blocking(&**session.tasks(), TASK, move || chain::number_max(&*held)).await?;
    decoders.last.fetch_max(saved, Ordering::Relaxed);
    Ok(AttachmentId(decoders.last.fetch_add(1, Ordering::Relaxed).wrapping_add(1)))
}

/// What tells the tracks of attachment `id` from those of others. One made from a file goes by the file and what it reads,
/// so its lanes are the same ones after a new start, and what it left in a saved project is found again.
pub(crate) fn name(id: AttachmentId, made: Option<&Made>, sources: &[Source]) -> String {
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
    let decoder = kept::decoder((asked.decoder.id().unwrap_or_default(), asked.params.as_ref()), asked.decoder.as_made());
    let made = asked.decoder.made();
    let id = next_id(decoders, session).await?;
    let recipe = Recipe {
        kind: Arc::clone(&kind),
        params: asked.params.map(|params| params.bytes.into_inner()).unwrap_or_default(),
        host: Arc::clone(decoders.host_of(script.is_some() || made.is_some())),
        name: name(id, made.as_ref(), &sources),
        wires: wires.clone(),
    };
    let kept = kept::form((id, decoder), &kind, (&asked.inputs, &wires));
    try_out(decoders, &**session, recipe.clone()).await?;
    let again = made.as_ref().and_then(|made| change(&mut locked(&decoders.attached), session, (made, &sources)));
    if let Some(attachment) = again {
        session.note(ChangeKind::Sources);
        return Ok(Attached { attachment, job: None });
    }
    let live: Vec<Source> = asked.live.iter().map(source).collect();
    let (sources, origin) = known((decoders, session, id), (&kind, wires), (sources, live)).await?;
    if !decoders.has_room() {
        return Err(too_many(ATTACHMENTS_MAX));
    }
    let shared = shared_of(session, (&kind, made.as_ref()), halt);
    let plan = Plan {
        id,
        recipe,
        sources,
        origin,
        actor,
        script,
        made,
        kept,
        shared,
        listed: Arc::downgrade(decoders),
    };
    let (following, first) = first_turn(session, plan).await?;
    begin((decoders, &at), following, first)
}

/// What the attachment of `kind` in `session`, made from a file or not, and its task share; `halt` ends a script.
pub(crate) fn shared_of(session: &Arc<dyn SessionHost>, (kind, made): (&Arc<DecoderKind>, Option<&Made>), halt: Halt) -> Arc<Shared> {
    let clock = Arc::clone(session.clock());
    let counts = Arc::new(Counts::new(Arc::new(move || Nanos::new(clock.now().raw()))));
    Arc::new(Shared::new(Arc::clone(kind), made, (counts, halt)))
}

/// `sources`, once each is known to `session` or among those `live`, and fits its input of `kind`; with where they come from.
async fn known(
    (decoders, session, id): (&Arc<Decoders>, &Arc<dyn SessionHost>, AttachmentId),
    (kind, wires): (&Arc<DecoderKind>, Vec<Wire>),
    (sources, live): (Vec<Source>, Vec<Source>),
) -> Reply<(Vec<Source>, Origin)> {
    let (held, kind) = (Arc::clone(session), Arc::clone(kind));
    let links = decoders.links(&**session);
    let check = move || {
        let captures = held.tapes().captures().clone();
        let origin = chain::origin_of((&links, &captures), &role(id), (&sources, &live));
        let origin = origin.map_err(|error| invalid(1, &error.to_string()))?;
        check_sources((&*held, &links, origin), (&kind, &wires), (&sources, &live))?;
        Ok((sources, origin))
    };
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
pub(crate) fn change(attached: &mut [Entry], session: &Arc<dyn SessionHost>, (made, sources): (&Made, &[Source])) -> Option<AttachmentId> {
    let is_it = |entry: &&mut Entry| is_of(entry, session) && entry.sources == sources && entry.shared.is_made_of(&made.file);
    let entry = attached.iter_mut().find(is_it)?;
    entry.shared.remake(made);
    entry.kept.decoder = kept::decoder(("", None), Some(made));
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
    /// What runs a decoder: another for one that `is_written` as a script or made from a file.
    pub(crate) fn host_of(&self, is_written: bool) -> &Arc<Host> {
        if is_written { &self.scripts } else { &self.host }
    }

    /// Forgets the attachments of sessions that ended; whether one more may be made.
    pub(crate) fn has_room(&self) -> bool {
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
        let there = made.and_then(|made| change(&mut attached, session, (made, &entry.sources)));
        if there.is_none() {
            attached.push(entry);
        }
        there
    }

    /// The decoders attached in `session`, for those that read their outputs.
    pub(crate) fn links(&self, session: &dyn SessionHost) -> Vec<Link> {
        let attached = locked(&self.attached);
        let link = |entry: &Entry| Link {
            role: role(entry.id),
            name: entry.name.clone(),
            sources: entry.sources.clone(),
            shared: Arc::clone(&entry.shared),
        };
        attached.iter().filter(|entry| is_in(entry, session)).map(link).collect()
    }

    /// Whether the decoder with the role `of` in `session` still offers `run` to those that read it.
    pub(crate) fn offers(&self, session: &dyn SessionHost, of: &str, run: RunId) -> bool {
        let attached = locked(&self.attached);
        let mut own = attached.iter().filter(|entry| is_in(entry, session) && role(entry.id) == of);
        own.any(|entry| entry.shared.outputs().contains(&run))
    }

    /// Takes the attachment `id` of `session`, whose task ends by itself, out of those attached. Two projects may each have one
    /// of that number.
    pub(super) fn forget(&self, session: &Weak<dyn SessionHost>, id: AttachmentId) {
        let is_it = |entry: &Entry| entry.id == id && core::ptr::addr_eq(entry.session.as_ptr(), session.as_ptr());
        locked(&self.attached).retain(|entry| !is_it(entry));
    }

    /// Starts the task of `following`, whose entry is listed, on the run `first` when there is one.
    pub(crate) fn start(
        &self,
        session: &Arc<dyn SessionHost>,
        (following, first): (Following, Option<Turn>),
        ends: Ends,
    ) -> std::io::Result<()> {
        let id = following.plan().id;
        // a recording begun as soon as this answers waits for it from its first item on
        following.wait_for_it(&**session, false);
        let started = session.tasks().spawn(TASK, Box::pin(decoding::follow(following, first, ends)));
        if started.is_err() {
            let captures = session.tapes().captures().clone();
            captures.keeps().detach(captures.store(), &role(id));
            self.forget(&Arc::downgrade(session), id);
        }
        started
    }
}

/// What a task gets of its entry: what tells it to stop, and whom it tells that it ended.
type Ends = (oneshot::Receiver<()>, oneshot::Sender<Result<(), String>>);

/// The entry of an attachment, and what its task gets of it.
pub(crate) struct Parts {
    pub(crate) entry: Entry,
    pub(crate) ends: Ends,
}

impl Parts {
    /// Those of `plan` in `session`; its project does not keep it yet.
    pub(crate) fn of(session: &Arc<dyn SessionHost>, plan: &Plan) -> Self {
        let (stop, stopped) = oneshot::channel();
        let (done, ended) = oneshot::channel();
        let entry = Entry {
            id: plan.id,
            session: Arc::downgrade(session),
            script: plan.script.as_ref().map(|script| script.id()),
            name: plan.recipe.name.clone(),
            sources: plan.sources.clone(),
            origin: plan.origin,
            shared: Arc::clone(&plan.shared),
            kept: plan.kept.clone(),
            is_kept: false,
            stop,
            ended,
        };
        Self { entry, ends: (stopped, done) }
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
    let Parts { entry, ends } = Parts::of(session, plan);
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
    if let Err(error) = decoders.start(session, (following, first), ends) {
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

pub(crate) fn is_of(entry: &Entry, session: &Arc<dyn SessionHost>) -> bool {
    is_in(entry, &**session)
}

fn is_in(entry: &Entry, session: &dyn SessionHost) -> bool {
    core::ptr::addr_eq(entry.session.as_ptr(), core::ptr::from_ref(session))
}

/// The answer to an attachment that `error` stops before it begins.
pub(crate) fn refusal(error: DecodeError) -> CallError<SessionError> {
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

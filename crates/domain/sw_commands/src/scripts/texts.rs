//! The texts of the scripts: what the project of each session holds, how a command changes it, and what is known of the
//! texts on this PC.
//!
//! The project is what counts. A script is changed there, as an entry of the caller, and its [Store] follows. No lock is
//! held while another is taken: a change says which state of the project it was planned on, and is planned again when
//! that is no more the state.

use super::{Reply, Scripting};
use crate::calls::connection;
use crate::edits::Args;
use crate::lock::locked;
use crate::process::Process;
use crate::state::Session;
use logweaver_marks::Text;
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use std::sync::atomic::Ordering;
use sw_api_types::{ActorId, ActorKind, EntryRef, SessionId};
use sw_script::known::Known;
use sw_script::store::{Put, Stamp, Store, Stored};
use sw_script_api::{ScriptId, ScriptInfoOwned, ScriptTextOwned, ScriptUse, ScriptsError};
use sw_session::scripts::{LeftOut, StoredScript};
use sw_session::{Editor, ItemError, TakeBackError, Tapes};
use sw_session_api::ChangeKind;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

/// Most times a change is planned again because the project changed meanwhile.
const TRIES_MAX: usize = 16;
/// Most items left out that are logged for one project.
const LEFT_OUT_LOGGED_MAX: usize = 16;

/// The texts of the process.
#[derive(Default)]
pub(crate) struct Texts {
    stores: HashMap<SessionId, Store>,
    /// The scripts this person, or an agent of theirs, wrote on this PC, and those the person ran here.
    known: Known,
    /// Whether a project had a script that is not known, since the app started. It stays so when the script goes: an
    /// agent may have read it.
    has_foreign: bool,
    /// The programs the person ran after they saw what they do, each with its list.
    seen: Known,
    /// Whether both were read from the disk.
    is_read: bool,
}

/// A list of texts of this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum List {
    Known,
    Seen,
}

/// A change of the project.
#[derive(Clone, Debug)]
pub(super) enum Write {
    /// A new script, or a new text of one.
    Text(Put),
    /// A new name of one.
    Name(Put),
    /// A script removed.
    Remove(EntryRef),
}

impl Texts {
    pub(super) fn store(&mut self, session: SessionId) -> &mut Store {
        self.stores.entry(session).or_default()
    }

    /// The scripts of `session`, with what is known on this PC.
    pub(super) fn read(&mut self, session: SessionId) -> (&Store, &Known) {
        (self.stores.entry(session).or_default(), &self.known)
    }

    fn list(&mut self, list: List) -> &mut Known {
        match list {
            List::Known => &mut self.known,
            List::Seen => &mut self.seen,
        }
    }

    /// Whether the person saw `listed`, what the script `text` does, or more, and ran it so.
    pub(super) fn saw(&mut self, session: SessionId, text: &ScriptTextOwned, listed: &BTreeSet<String>) -> Result<bool, ScriptsError> {
        let is_seen = self.store(session).saw(text.info.script, listed)?;
        Ok(is_seen || self.seen.holds(&with_list(&text.text, listed)))
    }

    /// Notes that the person runs the script `text` of `session`, and that they saw `listed`, what it does, when given.
    /// An edit made since `text` was read keeps its marks and is to be seen.
    pub(super) fn runs(&mut self, session: SessionId, text: &ScriptTextOwned, listed: Option<&BTreeSet<String>>) {
        let ScriptInfoOwned { script, revision, .. } = text.info;
        let (store, known) = self.read(session);
        if !store.get(script, known).is_ok_and(|now| now.info.revision == revision) {
            return;
        }
        let store = self.store(session);
        store.runs(script);
        if let Some(listed) = listed {
            store.sees(script, listed.clone());
        }
    }

    /// Whether a text that an actor of `kind` writes is known from now on. A person's is. An agent's is until the app
    /// meets a script from elsewhere: what the agent writes then may be that script, a little changed, so it waits for
    /// the person. A script's never is.
    fn may_learn(&self, kind: ActorKind) -> bool {
        kind == ActorKind::Person || (kind == ActorKind::Agent && !self.has_foreign)
    }

    /// Whether `text` was written or run on this PC.
    pub(super) fn knows(&self, text: &str) -> bool {
        self.known.holds(text)
    }

    /// Takes `stored` and `given`, what the project of `session` holds in the state `stamp`. Whether this is the first
    /// state of that project.
    fn follow(&mut self, session: SessionId, stamp: Stamp, (given, stored): (u32, Vec<Stored>)) -> bool {
        let store = self.stores.entry(session).or_default();
        let is_first = store.follow(stamp, given, stored);
        self.has_foreign = self.has_foreign || store.has_foreign(&self.known);
        is_first
    }
}

impl Scripting {
    /// The script `script` of `session` with its text, as of the last command, edit or opening there; its `info.waits`
    /// says whether a first run by the person is missing.
    pub(crate) fn script(&self, session: SessionId, script: ScriptId) -> Option<ScriptTextOwned> {
        let texts = locked(&self.texts);
        texts.stores.get(&session)?.get(script, &texts.known).ok()
    }

    /// The scripts of `session` that are for `used_as`, by name.
    pub(crate) fn of_use(&self, session: SessionId, used_as: ScriptUse) -> Vec<ScriptInfoOwned> {
        let texts = locked(&self.texts);
        let all = texts.stores.get(&session).map(|store| store.list(&texts.known).into_inner()).unwrap_or_default();
        all.into_iter().filter(|info| info.used_as == used_as).collect()
    }

    /// Whether session `id` has a script, which keeps it open.
    pub(crate) fn holds(&self, id: SessionId) -> bool {
        locked(&self.texts).stores.get(&id).is_some_and(|store| !store.is_empty())
    }

    /// Stops the runs of session `id`, which closed, and forgets its scripts.
    pub(crate) fn forget(&self, id: SessionId) {
        self.runs.stop_all(id);
        locked(&self.texts).stores.remove(&id);
    }
}

/// Reads the scripts of the project `session` opened, and what is known on this PC. It blocks on the disk. Call it
/// before the session's results are resumed: they ask for their scripts.
pub(crate) fn opened(process: &Process, session: &Session) {
    #[cfg(not(target_arch = "wasm32"))]
    if !locked(&process.scripts.texts).is_read
        && let Some(library) = disk::library(process)
    {
        take_lists(process, disk::lists(&library));
    }
    follow(process, session);
}

/// Follows a change of the project of `session` made past the `scripts` commands, such as an undo, and tells the
/// analyses and decoders whose text it changed, as `actor`.
pub(crate) fn project_changed(process: &Process, session: &Arc<Session>, actor: ActorId) {
    follow(process, session);
    let (changed, is_changed) = {
        let mut texts = locked(&process.scripts.texts);
        let store = texts.store(session.id);
        (store.take_changed(), store.take_is_changed())
    };
    tell(process, session, actor, changed);
    if is_changed {
        session.note(ChangeKind::Scripts);
    }
}

/// Tells the analyses and decoders of `scripts` that their text changed, went, or may run now.
pub(super) fn tell(process: &Process, session: &Arc<Session>, actor: ActorId, scripts: impl IntoIterator<Item = ScriptId>) {
    for script in scripts {
        process.decoders.text_changed(session, script);
        sw_jobs::scripted::text_changed(session, actor, script);
    }
}

/// Brings the store of `session` to what its project holds.
pub(super) fn follow(process: &Process, session: &Session) {
    let texts = &process.scripts.texts;
    let followed = locked(texts).stores.get(&session.id).and_then(Store::stamp);
    let (stamp, found) = {
        let tapes = session.tapes();
        let stamp = stamp(session, &tapes);
        if followed == Some(stamp) {
            return;
        }
        (stamp, tapes.scripts())
    };
    let stored = found.scripts.into_iter().map(|script| stored(process, script)).collect();
    let is_first = locked(texts).follow(session.id, stamp, (found.given, stored));
    if is_first {
        note_left_out(&found.left_out);
    }
}

/// The state `tapes`, those of `session`, are in.
fn stamp(session: &Session, tapes: &Tapes) -> Stamp {
    Stamp {
        project: session.stores.load(Ordering::Acquire),
        version: tapes.project_version(),
    }
}

fn stored(process: &Process, StoredScript { item, script, changed_by }: StoredScript) -> Stored {
    let is_person = |id: &ActorId| process.actors.get(*id).is_some_and(|actor| actor.kind == ActorKind::Person);
    Stored {
        item,
        script,
        changed_by,
        agent: changed_by.filter(|id| !is_person(id)),
    }
}

/// Logs the scripts of a project that were not read.
fn note_left_out(left_out: &[(EntryRef, LeftOut)]) {
    for (item, why) in left_out.iter().take(LEFT_OUT_LOGGED_MAX) {
        let number = match item {
            EntryRef::Project(at) => at.ordinal,
            _ => 0,
        };
        logweaver_marks::warn!(
            name: "scripts.left_out",
            "the script of the project's item {item} is not read: {why}",
            item: u64 = number,
            why: str = Text::format(format_args!("{why}")).as_str()
        );
    }
}

/// Makes the change `plan` gives for the scripts of `session`, as the caller of `cx`, and tells who depends on them. An
/// entry another actor makes meanwhile is never lost: the change is planned again on what the project holds then.
/// Returns what was written, and whether its text is known on this PC from now on.
pub(super) fn change(
    process: &Process,
    cx: &CallContext,
    session: &Arc<Session>,
    plan: impl Fn(&Store) -> Result<Write, ScriptsError>,
) -> Reply<(Write, bool)> {
    let caller = process.actors.me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    for _ in 0..TRIES_MAX {
        follow(process, session);
        let (planned_on, write, learns) = {
            let mut texts = locked(&process.scripts.texts);
            let store = texts.store(session.id);
            let (planned_on, write) = (store.stamp(), plan(store).map_err(CallError::Api)?);
            let learned = match &write {
                Write::Text(put) if texts.may_learn(caller.kind) => Some(put.script.text.clone()),
                _ => None,
            };
            // before the write, so nobody meets the new text while it waits
            if let Some(text) = &learned {
                texts.known.add(text);
            }
            (planned_on, write, learned.is_some())
        };
        let is_stale = Cell::new(false);
        let made = session.edit(
            cx,
            Args::FIRST,
            |tapes, by| {
                if planned_on != Some(stamp(session, tapes)) {
                    return Err(ItemError::TakeBack(TakeBackError::ChangedSince));
                }
                written(tapes, by, &write)
            },
            |error| {
                is_stale.set(matches!(error, ItemError::TakeBack(TakeBackError::ChangedSince)));
                None::<ScriptsError>
            },
        );
        match made {
            Ok(_) => {
                project_changed(process, session, caller.id);
                return Ok((write, learns));
            }
            Err(_) if is_stale.get() => {}
            Err(error) => return Err(error),
        }
    }
    Err(Error::unavailable("the project changes too fast to change its scripts").into())
}

/// Writes `write` into the project as `by`. A new script's number is kept first, so it stays given whatever happens to
/// the script.
fn written(tapes: &mut Tapes, by: Editor<'_>, write: &Write) -> Result<EntryRef, ItemError> {
    match write {
        Write::Text(Put { item: None, script }) => {
            tapes.keep_script_number(script.id).map_err(ItemError::Tape)?;
            tapes.put_script(by, None, script).map(|placed| placed.entry)
        }
        Write::Text(put) | Write::Name(put) => tapes.put_script(by, put.item, &put.script).map(|placed| placed.entry),
        Write::Remove(item) => tapes.delete_script(by, *item),
    }
}

/// `text` together with `listed`, what it does: the person saw this list for this text.
pub(super) fn with_list(text: &str, listed: &BTreeSet<String>) -> String {
    let mut both = text.to_owned();
    for path in listed {
        both.push('\0');
        both.push_str(path);
    }
    both
}

/// Takes what was read from the disk, unless another call did meanwhile.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the web build has no folder to read"))]
fn take_lists(process: &Process, (known, seen): (Known, Known)) {
    let mut texts = locked(&process.scripts.texts);
    if !texts.is_read {
        (texts.known, texts.seen, texts.is_read) = (known, seen, true);
    }
}

/// Reads what is known on this PC, once. Without the app's folders it is what this process learns.
pub(super) async fn read_lists(process: &Process) -> Result<(), Error> {
    #[cfg(not(target_arch = "wasm32"))]
    if !locked(&process.scripts.texts).is_read
        && let Some(library) = disk::library(process)
    {
        let lists = crate::host::blocking(&*process.tasks, "known-scripts", move || disk::lists(&library)).await?;
        take_lists(process, lists);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = process;
    Ok(())
}

/// Adds `text` to `list`, here and on the disk. A disk that refuses is logged: the text is then unknown at the next
/// start, and the person is asked once more.
pub(super) async fn remember(process: &Process, list: List, text: String) {
    locked(&process.scripts.texts).list(list).add(&text);
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(library) = disk::library(process) {
        let work = move || library.remember(list.into(), &text);
        let written = crate::host::blocking(&*process.tasks, "known-scripts", work).await;
        match written {
            Ok(Ok(())) => {}
            Ok(Err(error)) => disk::refused(&error),
            Err(error) => disk::refused(&error),
        }
    }
}

/// The lists on the disk.
#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use super::List;
    use crate::lock::locked;
    use crate::process::Process;
    use logweaver_marks::Text;
    use sw_script::known::Known;
    use sw_script::library::{self, Library};

    impl From<List> for library::List {
        fn from(list: List) -> Self {
            match list {
                List::Known => Self::Known,
                List::Seen => Self::Seen,
            }
        }
    }

    /// The folder of the lists; `None` for a process without folders.
    pub(super) fn library(process: &Process) -> Option<Library> {
        locked(&process.folders).as_ref().map(|folders| Library::new(folders.root().join("library")))
    }

    /// Both lists. One that cannot be read is empty: what was in it waits for a run again.
    pub(super) fn lists(library: &Library) -> (Known, Known) {
        let read = |list| {
            library.listed(list).unwrap_or_else(|error| {
                refused(&error);
                Known::default()
            })
        };
        (read(library::List::Known), read(library::List::Seen))
    }

    /// Logs that the disk refused a list.
    pub(super) fn refused(error: &dyn core::fmt::Display) {
        logweaver_marks::warn!(
            name: "scripts.known",
            "what is known of scripts on this PC is not read or kept: {error}",
            error: str = Text::format(format_args!("{error}")).as_str()
        );
    }
}

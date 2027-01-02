//! The texts of the scripts: what the project of each session holds, how a command changes it, and what is known of the
//! texts on this PC.
//!
//! The project is what counts. A script is changed there, as an entry of the caller, and its [Store] follows. No lock is
//! held while another is taken: a change says which state of the project it was planned on, and is planned again when
//! that is no more the state.

use super::{Reply, ScriptHost, ScriptedSession, Scripting, names};
use logweaver_marks::Text;
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::sync::Arc;
use sw_actors::FarText;
use sw_api_types::eventfull_core::PathEditOwned;
use sw_api_types::{ActorId, ActorKind, DataRoot, EntryRef, SessionId};
use sw_items::project_script::StoredScriptOwned;
use sw_script::far::FarTexts;
use sw_script::known::{Known, TextHash};
use sw_script::store::{Name, Put, Stamp, Store, Stored};
use sw_script_api::{CallListId, ScriptId, ScriptInfoOwned, ScriptTextOwned, ScriptUse, ScriptsError};
use sw_session::scripts::{LeftOut, StoredScripts};
use sw_session::{Editor, ItemError, TakeBackError, Tapes};
use sw_session_api::ChangeKind;
use sw_session_host::calls::connection;
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_si::Count;
use ww_si::units::Item;

/// Most times a change is planned again because the project changed meanwhile.
const TRIES_MAX: usize = 16;
/// Most scripts left out that are logged for one project.
const LEFT_OUT_LOGGED_MAX: usize = 16;

/// The texts of the process.
#[derive(Default)]
pub struct Texts {
    pub(super) stores: HashMap<SessionId, Store>,
    /// The scripts this person, or an agent of theirs, wrote on this PC, and those the person ran here.
    known: Known,
    /// Whether a project had a script that is not known, since the app started. It stays so when the script goes: an
    /// agent may have read it.
    has_foreign: bool,
    /// The programs the person ran after they saw what they do, each with its list.
    seen: Known,
    /// What the scripts of each project did when the person ran them ([Texts::ran]).
    ran: Known,
    /// The texts that an agent on another PC wrote any of, and those of them that are not on the disk yet.
    pub(super) far: FarTexts,
    pub(super) far_unsaved: FarTexts,
    /// What the person agreed that play starts, per entry of each project ([super::agreed]).
    pub(super) agreed: Known,
    /// Whether these were read from the disk.
    is_read: bool,
}

/// What names a project here: its file, and for one without a file its session in this run of the app.
pub(super) struct Place {
    pub(super) file: Option<String>,
    session: String,
}

impl Place {
    pub(super) fn of(session: &impl ScriptedSession) -> Self {
        let file = session.info().path.map(|path| path.0.to_string());
        Self {
            file,
            session: format!("{:032x}", u128::from_be_bytes(session.record())),
        }
    }

    pub(super) fn names(&self) -> impl Iterator<Item = &str> {
        self.file.as_deref().into_iter().chain([self.session.as_str()])
    }
}

/// A list of texts of this PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum List {
    Known,
    Seen,
    Ran,
    Agreed,
}

/// A change of the project.
#[derive(Clone, Debug)]
pub(super) enum Write {
    /// A new script, or a new text of one.
    Text(Put),
    /// A new name of one.
    Name(Put),
    /// A script from outside the project, as a new one or in the place of one: nobody here wrote its text, so it is not known
    /// by that.
    Taken(Put),
    /// A script removed.
    Remove(Name),
    /// Scripts of an older version brought in, and what is put beside them.
    BringIn(Vec<(Name, StoredScriptOwned)>, Option<PathEditOwned>),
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
            List::Ran => &mut self.ran,
            List::Agreed => &mut self.agreed,
        }
    }

    /// Notes that the person ran `script` of the project at `place`, which did `listed`. Returns what to remember of it on
    /// this PC: nothing while the project has no file.
    pub(super) fn ran(&mut self, place: &Place, script: ScriptId, listed: &BTreeSet<String>) -> Vec<String> {
        for project in place.names() {
            entries(project, script, listed).iter().for_each(|entry| self.ran.add(entry));
        }
        place.file.as_deref().map(|file| entries(file, script, listed)).unwrap_or_default()
    }

    /// The entries of `listed`, what `script` of the project at `place` does, that it did in no run of the person. None
    /// when they never ran it.
    pub(super) fn new_since(&self, place: &Place, script: ScriptId, listed: &BTreeSet<String>) -> BTreeSet<String> {
        let ran: Vec<&str> = place.names().filter(|name| self.ran.holds(&entry(name, script, ""))).collect();
        let is_new = |path: &&String| !ran.is_empty() && !ran.iter().any(|name| self.ran.holds(&entry(name, script, path)));
        listed.iter().filter(is_new).cloned().collect()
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

    /// Notes that `text` was made from `base`: what an agent on another PC wrote there is in it too.
    pub(super) fn is_made_from(&mut self, text: &str, base: &str) {
        let (hash, far) = (TextHash::of(text), self.far.of(TextHash::of(base)));
        if far.is_far() && !text.trim().is_empty() {
            self.far.add(hash, far.clone());
            self.far_unsaved.add(hash, far);
        }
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
        let new = store.note_far(&self.far);
        for (hash, far) in new {
            self.far.add(hash, far.clone());
            self.far_unsaved.add(hash, far);
        }
        self.has_foreign = self.has_foreign || store.has_foreign(&self.known);
        is_first
    }
}

impl Scripting {
    /// The script `script` of `session` with its text, as of the last command, edit or opening there; its `info.waits`
    /// says whether a first run by the person is missing.
    pub fn script(&self, session: SessionId, script: ScriptId) -> Option<ScriptTextOwned> {
        let texts = locked(&self.texts);
        texts.stores.get(&session)?.get(script, &texts.known).ok()
    }

    /// The scripts of `session` that are for `used_as`, by name, those of an older version with them.
    pub fn of_use(&self, session: SessionId, used_as: ScriptUse) -> Vec<ScriptInfoOwned> {
        let texts = locked(&self.texts);
        let all = texts.stores.get(&session).map(|store| store.list(&texts.known).into_inner()).unwrap_or_default();
        all.into_iter().filter(|info| info.used_as == used_as).collect()
    }

    /// Whether session `id` has a script, which keeps it open.
    pub fn holds(&self, id: SessionId) -> bool {
        locked(&self.texts).stores.get(&id).is_some_and(|store| !store.is_empty())
    }

    /// How many scripts of an older version `session` holds, as of the last command, edit or opening there.
    pub fn old_of(&self, session: SessionId) -> Count<Item, u32> {
        let texts = locked(&self.texts);
        let old = texts.stores.get(&session).map_or(0, |store| store.old().len());
        Count::new(u32::try_from(old).unwrap_or(u32::MAX))
    }

    /// Whether a script of `session` runs that lies at `path` or in the folder of that name.
    pub fn runs_below(&self, session: SessionId, path: &str) -> bool {
        let running: BTreeSet<ScriptId> = {
            let runs = self.runs.list(session);
            runs.iter().filter(|run| run.ended.is_none()).map(|run| run.script).collect()
        };
        let texts = locked(&self.texts);
        let Some(store) = texts.stores.get(&session).filter(|_| !running.is_empty()) else {
            return false;
        };
        let names = running.iter().filter_map(|script| store.get(*script, &texts.known).ok()).map(|text| text.info.name);
        names.map(|name| format!("{}{}", DataRoot::Scripts.prefix(), name.as_str())).any(|at| {
            let below = at.strip_prefix(path);
            below.is_some_and(|below| below.is_empty() || below.starts_with('/'))
        })
    }

    /// Stops the runs of session `id`, which closed, and forgets its scripts.
    pub fn forget(&self, id: SessionId) {
        self.runs.forget(id);
        self.drafts.forget(id);
        locked(&self.texts).stores.remove(&id);
    }
}

/// Reads the scripts of the project `session` opened, and what is known on this PC. It blocks on the disk. Call it
/// before the session's results are resumed: they ask for their scripts.
#[cfg(not(target_arch = "wasm32"))]
pub fn opened<H: ScriptHost>(host: &H, session: &H::Session) {
    if let Some(library) = disk::library(host) {
        if !locked(&host.scripting().texts).is_read {
            take_lists(host, disk::lists(&library));
        }
        // another process of the app may have noted a script of this project since
        let far = disk::far(&library);
        locked(&host.scripting().texts).far.join(far);
    }
    follow(host, session);
}

/// Follows a change of the project of `session` made past the `scripts` commands, such as an undo, and tells the
/// analyses and decoders whose text it changed, as `actor`. What an agent on another PC wrote of it is on the disk then.
pub async fn project_changed<H: ScriptHost>(host: &H, session: &Arc<H::Session>, actor: ActorId) {
    changed(host, session, actor);
    remember_far(host).await;
}

/// The same without the disk, for a change of a command that writes to it afterwards.
fn changed<H: ScriptHost>(host: &H, session: &Arc<H::Session>, actor: ActorId) {
    follow(host, session);
    let (changed, is_changed) = {
        let mut texts = locked(&host.scripting().texts);
        let store = texts.store(session.id());
        (store.take_changed(), store.take_is_changed())
    };
    tell(host, session, actor, changed);
    if is_changed {
        session.note(ChangeKind::Scripts);
    }
}

/// Tells the analyses and decoders of `scripts` that their text changed, went, or may run now.
pub(super) fn tell<H: ScriptHost>(host: &H, session: &Arc<H::Session>, actor: ActorId, scripts: impl IntoIterator<Item = ScriptId>) {
    for script in scripts {
        host.text_changed(session, actor, script);
    }
}

/// Brings the store of `session` to what its project holds.
pub(super) fn follow<H: ScriptHost>(host: &H, session: &H::Session) {
    let texts = &host.scripting().texts;
    let followed = locked(texts).stores.get(&session.id()).and_then(Store::stamp);
    let (stamp, found) = {
        let tapes = session.tapes();
        let stamp = stamp(session, &tapes);
        if followed == Some(stamp) {
            return;
        }
        (stamp, tapes.scripts())
    };
    let StoredScripts { scripts, old, given, left_out } = found;
    // what no script is read from keeps its place too
    let left_names = left_out.iter().filter_map(|(at, _)| at.strip_prefix(DataRoot::Scripts.prefix()));
    let mut taken: BTreeSet<String> = left_names.map(str::to_owned).collect();
    taken.extend(scripts.iter().map(|script| script.name.to_string()));
    let mut stored: Vec<Stored> = Vec::with_capacity(scripts.len() + old.len());
    for script in scripts {
        stored.push(of_actor(host, (script.name, script.value), script.changed_by));
    }
    for old in old {
        let name = names::of_old(&old.script.name, &mut taken);
        let value = StoredScriptOwned {
            id: old.script.id,
            used_as: old.script.used_as,
            revision: old.script.revision,
            text: old.script.text,
        };
        stored.push(Stored { is_old: true, ..of_actor(host, (name, value), old.changed_by) });
    }
    let is_first = locked(texts).follow(session.id(), stamp, (given, stored));
    if is_first {
        note_left_out(&left_out);
    }
}

/// The state `tapes`, those of `session`, are in.
fn stamp(session: &impl ScriptedSession, tapes: &Tapes) -> Stamp {
    Stamp { project: session.stores(), version: tapes.project_version() }
}

/// The script `value` at the path of `name`, changed last by `changed_by`.
fn of_actor<H: ScriptHost>(host: &H, (name, value): (Name, StoredScriptOwned), changed_by: Option<ActorId>) -> Stored {
    let far = changed_by.map_or(FarText::Absent, |id| host.actors().far_text_by(id));
    let is_person = |id: &ActorId| host.actors().get(*id).is_some_and(|actor| actor.kind == ActorKind::Person);
    Stored {
        name,
        value,
        is_old: false,
        changed_by,
        agent: changed_by.filter(|id| !is_person(id)),
        far,
    }
}

/// Logs the scripts of a project that were not read.
fn note_left_out(left_out: &[(String, LeftOut)]) {
    for (at, why) in left_out.iter().take(LEFT_OUT_LOGGED_MAX) {
        logweaver_marks::warn!(
            name: "scripts.left_out",
            "the project's {at} is not read as a script: {why}",
            at: str = Text::format(format_args!("{at}")).as_str(),
            why: str = Text::format(format_args!("{why}")).as_str()
        );
    }
}

/// Makes the change `plan` gives for the scripts of `session`, as the caller of `cx`, and tells who depends on them. An
/// entry another actor makes meanwhile is never lost: the change is planned again on what the project holds then.
/// Returns what was written, and whether its text is known on this PC from now on.
pub(super) fn change<H: ScriptHost>(
    host: &H,
    cx: &CallContext,
    session: &Arc<H::Session>,
    plan: impl Fn(&Store) -> Result<Write, ScriptsError>,
) -> Reply<(Write, bool)> {
    let caller = host.actors().me(connection(cx)).map_err(|error| Error::denied(error.to_string()))?;
    for _ in 0..TRIES_MAX {
        follow(host, session);
        let (planned_on, write, learns) = {
            let mut texts = locked(&host.scripting().texts);
            let store = texts.store(session.id());
            let (planned_on, write) = (store.stamp(), plan(store).map_err(CallError::Api)?);
            let learned = match &write {
                Write::Text(put) if texts.may_learn(caller.kind) => Some(put.value.text.clone()),
                _ => None,
            };
            // before the write, so nobody meets the new text while it waits
            if let Some(text) = &learned {
                texts.known.add(text);
            }
            (planned_on, write, learned.is_some())
        };
        let is_stale = Cell::new(false);
        let made = session.edit_scripts(
            cx,
            |tapes, by| {
                if planned_on != Some(stamp(&**session, tapes)) {
                    return Err(ItemError::TakeBack(TakeBackError::ChangedSince { by: None }));
                }
                written(tapes, by, &write)
            },
            |error| {
                is_stale.set(matches!(error, ItemError::TakeBack(TakeBackError::ChangedSince { .. })));
                matches!(error, ItemError::PathTaken).then_some(ScriptsError::NameTaken)
            },
        );
        match made {
            Ok(_) => {
                changed(host, session, caller.id);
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
        Write::Text(Put { had: None, name, value }) | Write::Taken(Put { had: None, name, value }) => {
            tapes.keep_script_number(value.id).map_err(ItemError::Tape)?;
            tapes.put_script(by, None, name, value)
        }
        Write::Text(put) | Write::Name(put) | Write::Taken(put) => {
            tapes.put_script(by, put.had.as_ref().map(|had| had.as_str()), &put.name, &put.value)
        }
        Write::Remove(name) => tapes.delete_script(by, name),
        Write::BringIn(scripts, beside) => tapes.bring_in(by, scripts, beside.clone()),
    }
}

/// Names `listed`, what `text` does, for the person who sees it.
pub(super) fn list_id(text: &str, listed: &BTreeSet<String>) -> CallListId {
    CallListId(TextHash::of(&with_list(text, listed)).first())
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

/// What is remembered of a run of `script` of the project `project` that did `listed`: that it ran, then each entry. The
/// oldest is forgotten first, and once the run is, nothing is called new.
fn entries(project: &str, script: ScriptId, listed: &BTreeSet<String>) -> Vec<String> {
    core::iter::once("")
        .chain(listed.iter().map(String::as_str))
        .map(|path| entry(project, script, path))
        .collect()
}

fn entry(project: &str, script: ScriptId, path: &str) -> String {
    format!("{project}\0{}\0{path}", script.0)
}

/// Takes what was read from the disk, unless another call did meanwhile.
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "the web build has no folder to read"))]
fn take_lists<H: ScriptHost>(host: &H, ([known, seen, ran, agreed], far): ([Known; 4], FarTexts)) {
    let mut texts = locked(&host.scripting().texts);
    if !texts.is_read {
        (texts.known, texts.seen, texts.ran) = (known, seen, ran);
        (texts.agreed, texts.is_read) = (agreed, true);
        texts.far.join(far);
    }
}

/// Reads what is known on this PC, once. Without the app's folders it is what this process learns.
pub(super) async fn read_lists<H: ScriptHost>(host: &H) -> Result<(), Error> {
    #[cfg(not(target_arch = "wasm32"))]
    if !locked(&host.scripting().texts).is_read
        && let Some(library) = disk::library(host)
    {
        let lists = sw_session_host::host::blocking(&**host.tasks(), "known-scripts", move || disk::lists(&library)).await?;
        take_lists(host, lists);
    }
    #[cfg(target_arch = "wasm32")]
    let _ = host;
    Ok(())
}

/// Adds `added` to `list`, here and on the disk. A disk that refuses is logged: the text is then unknown at the next
/// start, and the person is asked once more.
pub(super) async fn remember<H: ScriptHost>(host: &H, list: List, added: &[String]) {
    {
        let mut texts = locked(&host.scripting().texts);
        added.iter().for_each(|text| texts.list(list).add(text));
    }
    if added.is_empty() {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(library) = disk::library(host) {
        let added = added.to_vec();
        let work = move || library.remember(list.into(), &added);
        let written = sw_session_host::host::blocking(&**host.tasks(), "known-scripts", work).await;
        match written {
            Ok(Ok(())) => {}
            Ok(Err(error)) => disk::refused(&error),
            Err(error) => disk::refused(&error),
        }
    }
}

/// Writes to the disk which texts an agent on another PC wrote any of, those that are not there yet. A disk that refuses is
/// logged, and they are written with the next call. A damaged list takes none: it makes every text one that asks.
pub(super) async fn remember_far<H: ScriptHost>(host: &H) {
    // they stay until they are written: the caller may go while this waits
    let new = locked(&host.scripting().texts).far_unsaved.clone();
    if new.is_empty() {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(library) = disk::library(host) {
        let texts = new.clone();
        let work = move || library.remember_far(&texts);
        let is_done = match sw_session_host::host::blocking(&**host.tasks(), "far-scripts", work).await {
            Ok(Ok(())) => true,
            Ok(Err(error)) => {
                disk::refused(&error);
                error.kind() == std::io::ErrorKind::InvalidData
            }
            Err(error) => {
                disk::refused(&error);
                false
            }
        };
        if !is_done {
            return;
        }
    }
    locked(&host.scripting().texts).far_unsaved.forget(&new);
}

/// The lists on the disk.
#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use super::{List, ScriptHost};
    use logweaver_marks::Text;
    use sw_script::far::FarTexts;
    use sw_script::known::Known;
    use sw_script::library::{self, Library};

    impl From<List> for library::List {
        fn from(list: List) -> Self {
            match list {
                List::Known => Self::Known,
                List::Seen => Self::Seen,
                List::Ran => Self::Ran,
                List::Agreed => Self::Agreed,
            }
        }
    }

    /// The folder of the lists; `None` for a process without folders.
    pub(super) fn library(host: &impl ScriptHost) -> Option<Library> {
        host.library().map(Library::new)
    }

    /// All lists. One of [Known] that cannot be read is empty: what was in it waits for a run again.
    pub(super) fn lists(library: &Library) -> ([Known; 4], FarTexts) {
        let read = |list| {
            library.listed(list).unwrap_or_else(|error| {
                refused(&error);
                Known::default()
            })
        };
        (
            [library::List::Known, library::List::Seen, library::List::Ran, library::List::Agreed].map(read),
            far(library),
        )
    }

    /// The texts that an agent on another PC wrote any of. Where they cannot be read, any text may be one.
    pub(super) fn far(library: &Library) -> FarTexts {
        library.far().unwrap_or_else(|error| {
            refused(&error);
            FarTexts::unread()
        })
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

#[cfg(test)]
mod tests {
    use super::{FarTexts, TextHash, Texts};
    use sw_actors::FarText;

    #[test]
    fn a_text_typed_over_one_of_another_pc_is_noted_as_theirs() {
        let mut texts = Texts::default();
        let far = FarText::Of { program: "Claude".to_owned(), pc: "ann@build".to_owned() };
        texts.far.add(TextHash::of("theirs"), far.clone());
        texts.is_made_from("theirs, changed", "theirs");
        texts.is_made_from("mine, changed", "mine");
        assert_eq!(texts.far.of(TextHash::of("theirs, changed")), far.clone());
        assert_eq!(texts.far.of(TextHash::of("mine, changed")), FarText::Absent);
        assert_eq!(texts.far_unsaved, {
            let mut one = FarTexts::default();
            one.add(TextHash::of("theirs, changed"), far);
            one
        });
    }
}

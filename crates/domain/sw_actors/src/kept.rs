//! Grants kept on this PC: a person's "always" to an agent's question, which holds in every project and after a restart.
//!
//! One is for a program (Claude) on one PC, for the app or for one device by the hub's key, and for the effects that asked.
//! The list is a file of the app. It is read at each question it could answer, so one taken back in another window counts
//! no longer at once, and one that does not read grants nothing. The file is never opened while the actors are held.

#[cfg(not(target_arch = "wasm32"))]
#[path = "kept/file.rs"]
mod file;
#[cfg(target_arch = "wasm32")]
#[path = "kept/nowhere.rs"]
mod file;

pub(crate) use file::Store;

use crate::approvals::Settled;
use crate::call::Call;
use crate::far::{self, FarText};
use crate::policy::{self, Device};
use crate::registry::Connection;
use crate::seen;
use crate::state::{Actors, State, actor, is_far, person};
use crate::texts::{clipped, fit};
use core::time::Duration;
use std::sync::Arc;
use sw_actors_api::ActorsError;
use sw_api_types::{
    ActorId, ApprovalId, ApprovalStateOwned, DeviceKeyOwned, Effects, GrantId, KEPT_GRANTS_MAX, KEPT_TROUBLE_MAX, KeepsOwned,
    KeptGrantOwned, KeptGrantsOwned, LimitError, NotKept, PC_MAX, PROGRAM_NAME_MAX, RoleOwned, SessionTime, WallTime,
};
use ww_api::prelude::MaxLen;
use ww_si::Nanos;

/// How long a person's change of the list waits for another process that writes it.
const TURN_MAX: Duration = Duration::from_secs(2);
/// How old the time of the last use grows before the next use is written.
const USED_EVERY: Nanos<i64> = Nanos::new(3_600_000_000_000);
/// Most ids remembered of grants the list no longer has.
const IDS_MAX: usize = 4 * KEPT_GRANTS_MAX;

/// For whom and for what a yes is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Scope {
    /// The agent's program: "Claude".
    pub(crate) program: String,
    /// The other PC it runs on; `None` for this one.
    pub(crate) pc: Option<String>,
    /// The device by the hub's key, and the role it had; `None` for the app.
    pub(crate) device: Option<(String, String)>,
    /// It is for the reading of files of this PC, which has no effects, and for nothing else.
    pub(crate) files: bool,
}

impl Scope {
    /// Whether both are for the same program on the same PC and the same device, whatever its role, or both for files.
    fn is_same(&self, other: &Self) -> bool {
        let key = |scope: &Self| scope.device.as_ref().map(|(key, _)| key.clone());
        self.program == other.program && self.pc == other.pc && self.files == other.files && key(self) == key(other)
    }
}

/// A grant of the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) scope: Scope,
    pub(crate) effects: Effects,
    pub(crate) given: WallTime,
    pub(crate) used: Option<WallTime>,
}

impl Entry {
    /// Whether it grants the same as `other`, whenever it was given.
    pub(crate) fn grants_as(&self, other: &Self) -> bool {
        self.effects == other.effects && self.scope.is_same(&other.scope)
    }

    /// Whether it lets a call of `scope` do all of `asked`.
    fn covers(&self, scope: &Scope, asked: Effects) -> bool {
        self.scope.is_same(scope) && self.effects.contains(asked)
    }

    /// Whether a use `at` is to be written: the last one written is long ago, or later than now.
    fn is_use_due(&self, at: WallTime) -> bool {
        self.used.is_none_or(|used| at < used || at.coord.saturating_sub(used.coord) >= USED_EVERY)
    }
}

/// Why the list was not changed.
#[derive(Debug)]
#[cfg_attr(target_arch = "wasm32", expect(dead_code, reason = "a page of the web has no list to change"))]
pub(crate) enum ChangeError {
    /// Another process writes it.
    Busy,
    /// It holds [KEPT_GRANTS_MAX] already.
    Full,
    /// The disk, or a list that does not read; says why.
    Disk(String),
}

/// The list of this PC, and the ids its grants have in this process.
#[derive(Default)]
pub(crate) struct Kept {
    /// `None` where the app keeps no files.
    store: Option<Arc<Store>>,
    ids: Vec<(Entry, GrantId)>,
    /// Why the last change was not written.
    trouble: Option<String>,
}

impl Kept {
    pub(crate) fn store(&self) -> Option<Arc<Store>> {
        self.store.clone()
    }

    fn of(&self, id: GrantId) -> Option<Entry> {
        self.ids.iter().find(|(_, known)| *known == id).map(|(entry, _)| entry.clone())
    }
}

/// The id of `entry`, the same for as long as the list has it; from the numbers of all grants.
fn id_of(state: &mut State, entry: &Entry) -> GrantId {
    let is_it = |known: &Entry| known.grants_as(entry) && known.given == entry.given;
    if let Some((_, id)) = state.kept.ids.iter().find(|(known, _)| is_it(known)) {
        return *id;
    }
    let id = state.grants.next_id();
    let over = (state.kept.ids.len() + 1).saturating_sub(IDS_MAX);
    state.kept.ids.drain(..over);
    state.kept.ids.push((entry.clone(), id));
    id
}

/// Whether `key` names one device wherever it is plugged in: a USB device by a serial number. A key that names a port, the
/// probe before a chip, a node of a bus or a name on the network passes to whatever takes that place.
pub(crate) fn names_one_device(key: &str) -> bool {
    let mut parts = key.split(':');
    let is_usb = parts.next() == Some("usb");
    let mut has_text = || parts.next().is_some_and(|part| !part.is_empty() && !part.contains('@'));
    is_usb && has_text() && has_text() && has_text()
}

/// The commands no yes is kept for, and that no kept one covers: a picture or a film of what is marked private or of the whole
/// window, a film with the voice of the person, the frames of the cameras of a project,
/// another release in the place of this one, and another firmware in a device.
const GUARDED: [&str; 9] = [
    "camera.see_frames",
    "firmware.update",
    "picture.private_tile",
    "picture.save_window",
    "picture.video.start_private_tile",
    "picture.video.start_window",
    "picture.video.start_with_voice",
    "picture.window",
    "updates.switch",
];

/// Whether a yes to the command of the app at `path` is never kept, whatever its effects are.
pub fn is_guarded(path: &str) -> bool {
    GUARDED.contains(&path)
}

/// Why no yes to `call` can be kept, whoever made it; `asked` are the effects that ask, those of `written` by a rule that a
/// person wrote.
fn ruled_out(call: &Call<'_>, (asked, written): (Effects, Effects)) -> Option<NotKept> {
    if call.asks_each_time() || call.once {
        Some(NotKept::EachTime)
    } else if is_guarded(call.path) {
        Some(NotKept::Guarded)
    } else if policy::is_by_hand(call.effects.union(asked)) {
        Some(NotKept::Permanent)
    } else if call.effects.is_empty() || !call.effects.unknown().is_empty() {
        Some(NotKept::Undeclared)
    } else {
        (written != Effects::NONE).then_some(NotKept::OwnRule)
    }
}

/// The scope in which a yes to `call`, made for the actor `of`, can be kept; `asks` are the effects that ask, and those of
/// them that a rule written by a person asks about.
pub(crate) fn scope_of(state: &State, call: &Call<'_>, of: ActorId, asks: (Effects, Effects)) -> Result<Scope, NotKept> {
    if let Some(why) = ruled_out(call, asks) {
        return Err(why);
    }
    let tile = state.registry.tile_of(of).ok_or(NotKept::NoAgent)?;
    let program = tile.program().ok_or(NotKept::NoAgent)?;
    let device = match call.device {
        Device::App => None,
        Device::Role { name, key } => {
            let key = key.filter(|key| names_one_device(key)).ok_or(NotKept::Device)?;
            Some((key.to_owned(), name.to_owned()))
        }
    };
    if state.kept.store.is_none() {
        return Err(NotKept::NoFiles);
    }
    Ok(Scope {
        program: program.to_owned(),
        pc: tile.pc().map(str::to_owned),
        device,
        files: false,
    })
}

/// The scope in which a yes to reading files of this PC can be kept for `actor`: that of the agent on another PC it is, runs
/// for, or holds the text of. None is kept for a script of several.
pub(crate) fn files_scope(state: &State, actor: ActorId) -> Result<Scope, NotKept> {
    let FarText::Of { program, pc } = far::text_by(state, actor) else {
        return Err(NotKept::NoAgent);
    };
    if state.kept.store.is_none() {
        return Err(NotKept::NoFiles);
    }
    Ok(Scope { program, pc: Some(pc), device: None, files: true })
}

/// What an approval says of `scope`.
pub(crate) fn shown(scope: &Result<Scope, NotKept>) -> KeepsOwned {
    let program = scope.as_ref().map(|scope| fit::<PROGRAM_NAME_MAX>(&scope.program));
    match program {
        Ok(Some(program)) => KeepsOwned::For { program },
        Ok(None) => KeepsOwned::Not { why: NotKept::NoAgent },
        Err(why) => KeepsOwned::Not { why: *why },
    }
}

/// The use of a kept grant that is to be written.
pub(crate) struct Use {
    pub(crate) store: Arc<Store>,
    pub(crate) entry: Entry,
    pub(crate) at: WallTime,
}

/// The grant of `list` that lets a call of `scope` do all of `asked` at `now`, and its use where that is to be written.
pub(crate) fn cover(
    state: &mut State,
    (list, scope): (&[Entry], &Scope),
    asked: Effects,
    now: SessionTime,
) -> Option<(GrantId, Option<Use>)> {
    let entry = list.iter().find(|entry| entry.covers(scope, asked))?;
    let id = id_of(state, entry);
    let store = state.kept.store()?;
    let at = store.wall(now);
    let due = entry.is_use_due(at).then(|| Use { store, entry: entry.clone(), at });
    Some((id, due))
}

/// `entry` as the commands give it, under `id`; `None` for a text longer than they hold, which the list never has.
fn told(entry: &Entry, id: GrantId) -> Option<KeptGrantOwned> {
    let (device, role) = match &entry.scope.device {
        Some((key, role)) => (Some(DeviceKeyOwned(fit(key)?)), Some(RoleOwned(fit(role)?))),
        None => (None, None),
    };
    let pc = match &entry.scope.pc {
        Some(pc) => Some(fit::<PC_MAX>(pc)?),
        None => None,
    };
    Some(KeptGrantOwned {
        id,
        program: fit(&entry.scope.program)?,
        pc,
        device,
        role,
        files: entry.scope.files,
        effects: entry.effects,
        given: entry.given,
        used: entry.used,
    })
}

/// `text` as the page shows it.
fn trouble(text: &str) -> MaxLen<String, KEPT_TROUBLE_MAX> {
    MaxLen::new(clipped(text, KEPT_TROUBLE_MAX)).expect("clipped to KEPT_TROUBLE_MAX")
}

impl Actors {
    /// Keeps the grants for always in `folder`, a private one of the app; `wall_zero` is the calendar's time at the zero of
    /// the session's. Without a folder no yes is kept, and none counts.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn keep_in(&self, folder: &std::path::Path, wall_zero: WallTime) {
        let store = Arc::new(Store::new(folder, wall_zero));
        self.lock().kept.store = Some(store);
    }

    /// Whether the caller on `connection` asks before it reads a file outside the app's folders: an agent on another PC,
    /// its script or one that holds its text, unless a person said always. It reads a file.
    pub fn asks_to_read(&self, connection: Connection) -> bool {
        let (scope, store) = {
            let state = self.lock();
            if !is_far(&state, connection) {
                return false;
            }
            let Some(caller) = state.registry.on(connection) else { return true };
            (files_scope(&state, caller.id), state.kept.store())
        };
        let (Ok(scope), Some(store)) = (scope, store) else { return true };
        let list = store.read().unwrap_or_default();
        !list.iter().any(|entry| entry.covers(&scope, Effects::NONE))
    }

    /// Whether `grant` is one kept on this PC, so [Self::revoke] writes a file.
    pub fn is_kept(&self, grant: GrantId) -> bool {
        self.lock().kept.of(grant).is_some()
    }

    /// The grants kept on this PC; a person only. It reads a file.
    ///
    /// # Errors
    ///
    /// [ActorsError::NotAPerson], and [ActorsError::UnknownActor] for a connection without an actor.
    pub fn kept_grants(&self, caller: Connection) -> Result<KeptGrantsOwned, ActorsError> {
        let store = {
            let state = self.lock();
            person(&state, caller)?;
            state.kept.store()
        };
        let read = store.as_ref().map(|store| store.read());
        let mut state = self.lock();
        let (list, why) = match read {
            Some(Ok(list)) => (list, state.kept.trouble.clone()),
            Some(Err(why)) => (Vec::new(), Some(why)),
            None => (Vec::new(), Some(NotKept::NoFiles.to_string())),
        };
        let grants = list.iter().filter_map(|entry| told(entry, id_of(&mut state, entry)));
        let grants = MaxLen::new(grants.take(KEPT_GRANTS_MAX).collect()).expect("cut to KEPT_GRANTS_MAX");
        Ok(KeptGrantsOwned { grants, trouble: why.as_deref().map(trouble) })
    }

    /// Answers `approval` with a yes that is kept on this PC. The list is written first, so an answer that was taken is also
    /// kept; where the call ended meanwhile, the grant stays. It writes a file.
    pub(crate) fn answer_always(&self, caller: Connection, approval: ApprovalId, now: SessionTime) -> Result<(), ActorsError> {
        let (entry, store) = self.change(|state| {
            person(state, caller)?;
            state.approvals.expire_due(now);
            let taken = state.approvals.approvable(approval)?;
            let not_kept = |why| ActorsError::NotKept { why };
            let scope = taken.scope.map_err(not_kept)?;
            let store = state.kept.store().ok_or(not_kept(NotKept::NoFiles))?;
            let given = store.wall(now);
            let effects = if scope.files { Effects::NONE } else { taken.asked };
            Ok((Entry { scope, effects, given, used: Some(given) }, store))
        })?;
        let written = store.add(&entry, TURN_MAX);
        self.change(|state| {
            let entry = noted(state, written)?;
            state.grants.touch();
            let by = person(state, caller)?;
            let taken = state.approvals.approvable(approval)?;
            state.refusals.approved(&taken.question);
            let grant = Some(id_of(state, &entry));
            let approved = ApprovalStateOwned::Approved { by, grant };
            state.approvals.settle(approval, approved, Settled::Approved { by, grant }).map(|_| ())
        })
    }

    /// Ends a grant of an actor the caller sees ([crate::Seen]); any actor may, as it only takes leave away. One kept on this
    /// PC only a person takes back, which writes a file.
    ///
    /// # Errors
    ///
    /// [ActorsError::UnknownGrant], [ActorsError::NotAPerson], and [ActorsError::NotKept] where the list is not written: then
    /// the grant still holds.
    pub fn revoke(&self, caller: Connection, grant: GrantId) -> Result<(), ActorsError> {
        let kept = self.change(|state| {
            actor(state, caller)?;
            let Some(entry) = state.kept.of(grant) else {
                let seen = seen::by(state, caller);
                return state.grants.revoke(grant, |of| seen.has(of)).map(|()| None);
            };
            person(state, caller)?;
            Ok(state.kept.store().map(|store| (entry, store)))
        })?;
        let Some((entry, store)) = kept else { return Ok(()) };
        let written = store.remove(&entry, TURN_MAX);
        self.change(|state| {
            noted(state, written)?;
            state.kept.ids.retain(|(known, _)| !known.grants_as(&entry));
            state.grants.touch();
            Ok(())
        })
    }
}

/// What came of a change of the list, whose failure the page shows until the next one.
fn noted<T>(state: &mut State, written: Result<T, ChangeError>) -> Result<T, ActorsError> {
    state.kept.trouble = None;
    let why = match written {
        Ok(done) => return Ok(done),
        Err(ChangeError::Full) => {
            return Err(ActorsError::Limit { limit: LimitError::TooMany { max: KEPT_GRANTS_MAX as u32 } });
        }
        Err(ChangeError::Busy) => NotKept::Busy,
        Err(ChangeError::Disk(why)) => {
            state.kept.trouble = Some(why);
            state.grants.touch();
            NotKept::Disk
        }
    };
    Err(ActorsError::NotKept { why })
}

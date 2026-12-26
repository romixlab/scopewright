//! Files taken in.

use super::media::{LOOKED_AT_MAX, media_type};
use super::{check_new, locked};
use crate::seen::{Let, Lying, Mark};
use crate::tables::{check_kept, store_error};
use eventfull_core::{
    Actor, CallOwned, EditPathsOwned, EntryRef, PathBlobOwned, PathContentOwned, PathEditOwned, PathValueOwned, PutPathOwned,
};
use eventfull_store::{BlobWriter, CallMadeError, Store};
use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use sw_api_types::{ActorId, DataRoot, LimitError};
use sw_data_api::{DataError, DiskError, NewPartOwned, PartContentOwned, PathError};
use ww_si::Bytes;

/// Most files of one project that agents, tools and scripts give at once.
pub const PUTS_MAX: usize = 32;
/// Most files one connection gives at once, so that none keeps the others out.
pub const PUTS_OF_ONE_MAX: usize = 8;

/// A file on its way into a project, a part at a time. Nothing is at its path until [finish](Self::finish); dropped before,
/// it leaves nothing that is listed.
#[derive(Debug)]
pub struct FileWriter {
    store: Arc<Store>,
    writer: BlobWriter,
    path: String,
    replace: bool,
    /// The bytes that say what it is.
    first: Vec<u8>,
}

impl FileWriter {
    /// Begins a file that will lie at `path` of `store`, in the place of what is there with `replace`.
    ///
    /// # Errors
    ///
    /// [PathError::Malformed] for a path with a name no file may have, [PathError::WrongRoot] for one not under `files/`,
    /// [PathError::Taken] for one in use without `replace`, [PathError::Dropping] in a session that drops its oldest.
    pub fn begin(store: &Arc<Store>, path: &str, replace: bool) -> Result<Self, DataError> {
        if check_new(path)? != DataRoot::Files {
            return Err(DataError::Path { why: PathError::WrongRoot });
        }
        check_kept(store)?;
        if !replace && store.path_value(path).is_some() {
            return Err(taken());
        }
        Ok(Self {
            store: Arc::clone(store),
            writer: store.blob_writer(),
            path: path.to_owned(),
            replace,
            first: Vec::new(),
        })
    }

    /// Adds `part`, of any length.
    ///
    /// # Errors
    ///
    /// The project takes no more bytes, or no more files at once; the file is then given up.
    pub fn write(&mut self, part: &[u8]) -> Result<(), DataError> {
        let looks_at = LOOKED_AT_MAX.saturating_sub(self.first.len()).min(part.len());
        self.first.extend_from_slice(part.get(..looks_at).unwrap_or_default());
        self.writer.write(part).map_err(|error| store_error(&error))
    }

    /// The bytes written until now.
    #[must_use]
    pub fn written(&self) -> Bytes<u64> {
        self.writer.written()
    }

    /// Puts the file at its path, by one entry of `by`, which one undo takes back.
    ///
    /// # Errors
    ///
    /// [PathError::Taken] where something came to the path since the file was begun, without `replace`; [PathError::Changed]
    /// where something else lies there than was `seen`.
    pub fn finish(self, by: Actor, seen: Option<Mark>) -> Result<EntryRef, DataError> {
        let media_type = media_type(&self.path, &self.first).to_owned();
        let blob = self.writer.finish().map_err(|error| store_error(&error))?;
        let (path, replace) = (self.path, self.replace);
        let made = self.store.call_made_as(by, |model, _| {
            if !replace && model.state.paths.contains_key(&path) {
                return Err(taken());
            }
            Lying::check(model, &[&path], seen)?;
            let content = PathContentOwned::Blob(PathBlobOwned { blob, media_type: Some(media_type) });
            let value = PathValueOwned { content, runs: Vec::new(), blobs: Vec::new() };
            let put = PutPathOwned { path, value, moved_from: None };
            Ok(CallOwned::EditPaths(EditPathsOwned { edits: vec![PathEditOwned::Put(put)] }))
        });
        made.map_err(|error| match error {
            CallMadeError::Maker(error) => error,
            CallMadeError::Store(error) => store_error(&error),
        })
    }
}

fn taken() -> DataError {
    DataError::Path { why: PathError::Taken }
}

/// A file begun: `None` once it is over.
type Put = Arc<Mutex<Option<Begun>>>;

/// A file on its way in.
struct Begun {
    writer: FileWriter,
    extent: Extent,
    share: Share,
}

/// A file begun, and by whom.
struct Slot {
    put: Put,
    is_a_persons: bool,
}

/// Who gives a part.
#[derive(Debug, Clone, Copy)]
pub struct Giver {
    /// Their connection.
    pub connection: u64,
    /// Who they are, on any connection.
    pub actor: ActorId,
    /// Whether it is a person: what others give at once never keeps theirs out.
    pub is_person: bool,
}

/// The room on the drive as a part comes.
#[derive(Debug, Clone, Copy)]
pub struct Room {
    /// The bytes free; `None` where the system does not tell.
    pub free: Option<Bytes<u64>>,
    /// Those that stay free.
    pub keep: Bytes<u64>,
}

/// What a yes of the person let a part do.
#[derive(Debug, Clone, Copy, Default)]
pub struct Leave {
    /// How large the file may get.
    pub lets: Let,
    /// What lay at the path as they were asked, which the last part takes the place of.
    pub over: Option<Mark>,
}

/// How much one part gives.
#[derive(Debug, Clone, Copy)]
pub struct PartSize {
    /// Where it begins.
    pub at: Bytes<u64>,
    /// The bytes it adds.
    pub adds: Bytes<u64>,
    /// The size it names for the whole file.
    pub whole: Option<Bytes<u64>>,
}

impl PartSize {
    fn of(part: &NewPartOwned) -> Self {
        Self { at: part.at, adds: super::adds(part), whole: part.whole }
    }

    /// Where it ends.
    #[must_use]
    pub fn end(self) -> Bytes<u64> {
        self.at.saturating_add(self.adds)
    }

    /// The bytes to come of a file of the size `whole`, this part among them; those of this part where no size is named.
    fn needs(self, whole: Option<Bytes<u64>>) -> Bytes<u64> {
        whole.map_or(self.adds, |whole| whole.saturating_sub(self.at))
    }
}

/// How large a file gets.
#[derive(Debug, Clone, Copy)]
struct Extent {
    /// As its first part said.
    whole: Option<Bytes<u64>>,
    /// How large the person let it get in the room that stays free.
    fills_to: Option<Bytes<u64>>,
}

impl Extent {
    /// The same after a yes to `size` in `room`: for the whole file, or where it names no size for half of what is free.
    fn let_fill(self, size: PartSize, room: Room) -> Self {
        let half = Bytes::new(room.free.map_or(0, |free| free.get() / 2));
        let some = size.at.saturating_add(half).max(size.end());
        Self { fills_to: Some(self.whole.unwrap_or(some)), ..self }
    }

    /// Refuses a part of this `size` that would leave less in `room` than stays free, but for what the person let it take.
    fn fits(self, size: PartSize, room: Room) -> Result<(), DataError> {
        let is_let = self.fills_to.is_some_and(|to| size.end() <= to);
        let keep = if is_let { Bytes::new(0) } else { room.keep };
        crate::disk::room(room.free, keep, size.needs(self.whole))
    }

    /// Refuses a part that makes the file another size than its first part said.
    fn holds(self, size: PartSize, is_last: bool) -> Result<(), DataError> {
        let is_said = size.whole.is_none() || size.whole == self.whole;
        let is_so = self.whole.is_none_or(|whole| if is_last { size.end() == whole } else { size.end() <= whole });
        if is_said && is_so {
            Ok(())
        } else {
            Err(DataError::Disk { why: DiskError::OtherSize })
        }
    }
}

/// The bytes one giver gave that are listed nowhere and that nobody was asked about: of files that are open, and given up.
#[derive(Debug, Clone, Copy, Default)]
struct Tally {
    unasked: Bytes<u64>,
    /// How often a yes set it back.
    round: u64,
}

type Tallies = Arc<Mutex<BTreeMap<ActorId, Tally>>>;

/// What one file has of its giver's [Tally]. It stays there unless the file is listed.
struct Share {
    all: Tallies,
    of: ActorId,
    /// Those of [Tally::unasked] since `round`.
    unasked: Bytes<u64>,
    round: u64,
    /// The person let it be as large as it gets.
    is_let: bool,
}

impl Share {
    /// What this has of `tally` now.
    fn own(&self, tally: Tally) -> Bytes<u64> {
        if self.round == tally.round { self.unasked } else { Bytes::new(0) }
    }

    fn add(&mut self, bytes: Bytes<u64>) {
        if self.is_let {
            return;
        }
        let mut all = locked(&self.all);
        let tally = all.entry(self.of).or_default();
        self.unasked = self.own(*tally).saturating_add(bytes);
        self.round = tally.round;
        tally.unasked = tally.unasked.saturating_add(bytes);
    }

    /// The person said yes to all of it, with what its giver gave before.
    fn let_all(&mut self) {
        self.is_let = true;
        let mut all = locked(&self.all);
        let tally = all.entry(self.of).or_default();
        *tally = Tally { unasked: Bytes::new(0), round: tally.round.wrapping_add(1) };
    }

    /// The file is listed: anyone sees it, and an undo takes it back.
    fn listed(self) {
        if let Some(tally) = locked(&self.all).get_mut(&self.of) {
            tally.unasked = tally.unasked.saturating_sub(self.own(*tally));
        }
    }
}

/// What a part comes to, as the person is asked about it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Weighed {
    /// The size of the file: all of it where that is known, else with this part.
    pub size: Bytes<u64>,
    /// Whether that is all of it.
    pub is_whole: bool,
    /// What the giver gave beside it that is listed nowhere and that nobody was asked about.
    pub others: Bytes<u64>,
    /// Whether it passes the limit, alone or with the others, and was not let.
    pub is_large: bool,
    /// Whether it takes of the room that stays free, and was not let. One that the drive cannot hold is refused, not asked for.
    pub fills: bool,
}

impl Weighed {
    /// Of a file of this `size` that comes at once, into `room` and against `limit`.
    #[must_use]
    pub fn alone(size: Bytes<u64>, room: Room, limit: Bytes<u64>) -> Self {
        let fits = |keep| crate::disk::room(room.free, keep, size).is_ok();
        Self {
            size,
            is_whole: true,
            others: Bytes::new(0),
            is_large: size > limit,
            fills: fits(Bytes::new(0)) && !fits(room.keep),
        }
    }
}

/// The files of one project that callers give in parts, each by the connection that began it.
pub struct Puts {
    store: Arc<Store>,
    open: Mutex<BTreeMap<(u64, String), Slot>>,
    tallies: Tallies,
}

/// What a part made of a file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    /// Where the next part begins.
    pub next: Bytes<u64>,
    /// The entry that put the file at its path, after its last part.
    pub entry: Option<EntryRef>,
}

impl Puts {
    /// The files that go into the project `store`.
    #[must_use]
    pub fn new(store: &Arc<Store>) -> Self {
        Self {
            store: Arc::clone(store),
            open: Mutex::default(),
            tallies: Arc::default(),
        }
    }

    /// Whether these go into the project `store`.
    #[must_use]
    pub fn is_of(&self, store: &Arc<Store>) -> bool {
        Arc::ptr_eq(&self.store, store)
    }

    /// What the part of this `size` of the file at `path` comes to from `giver`, into `room` and against `limit`, above which a
    /// file is large. Nothing is taken yet.
    #[must_use]
    pub fn weigh(&self, giver: Giver, (path, size): (&str, PartSize), room: Room, limit: Bytes<u64>) -> Weighed {
        let put = locked(&self.open).get(&(giver.connection, path.to_owned())).map(|slot| Arc::clone(&slot.put));
        let first = Extent { whole: size.whole, fills_to: None };
        let tally = locked(&self.tallies).get(&giver.actor).copied().unwrap_or_default();
        // a part at 0 begins another file: what was given of the one there counts beside it
        let there = put.filter(|_| size.at != Bytes::new(0)).and_then(|put| {
            let begun = locked(&put);
            begun.as_ref().map(|begun| (begun.extent, begun.share.own(tally), begun.share.is_let))
        });
        let (extent, own, is_let) = there.unwrap_or((first, Bytes::new(0), false));
        let others = tally.unasked.saturating_sub(own);
        let all = extent.whole.unwrap_or(size.end()).max(size.end());
        // one that is not as its first part said is refused, not asked for
        let is_so = extent.holds(size, false).is_ok();
        let is_large = is_so && !is_let && all.saturating_add(others) > limit;
        let is_held = crate::disk::room(room.free, Bytes::new(0), size.needs(extent.whole)).is_ok();
        Weighed {
            size: all,
            is_whole: extent.whole.is_some(),
            others,
            is_large,
            fills: is_so && is_held && extent.fits(size, room).is_err(),
        }
    }

    /// Takes the next `part` of a file from `giver`, who acts as `by`, into `room`, with the `leave` a person gave. A part that
    /// begins at 0 begins the file, also one that this connection gave a part of before.
    ///
    /// # Errors
    ///
    /// As [FileWriter]'s, after which the file is begun anew. These change nothing: [DiskError::NotNext] with where the next
    /// part begins, [DiskError::OtherReplace] and [DiskError::OtherSize] for a part that says otherwise than the first,
    /// [DiskError::NoRoom], and [LimitError::TooMany] for more than [PUTS_OF_ONE_MAX] files at once of one connection, or [PUTS_MAX] of all who are
    /// no person.
    pub fn take(&self, giver: Giver, by: Actor, part: &NewPartOwned, room: Room, leave: Leave) -> Result<Taken, DataError> {
        let key = (giver.connection, part.path.0.to_string());
        let size = PartSize::of(part);
        let now = |extent: Extent| {
            let extent = if leave.lets.fills { extent.let_fill(size, room) } else { extent };
            extent.holds(size, part.is_last).and_then(|()| extent.fits(size, room)).map(|()| extent)
        };
        if part.at == Bytes::new(0) {
            // before it is begun, which would give up the one there
            now(Extent { whole: part.whole, fills_to: None })?;
        }
        let put = self.put(&key, giver, part)?;
        let mut held = locked(&put);
        let Some(begun) = held.as_mut() else {
            return Err(not_next(Bytes::new(0)));
        };
        let has = begun.writer.written();
        if part.at != has {
            return Err(not_next(has));
        }
        if part.replace != begun.writer.replace {
            return Err(DataError::Disk { why: DiskError::OtherReplace });
        }
        begun.extent = now(begun.extent)?;
        if leave.lets.is_large {
            begun.share.let_all();
        }
        begun.share.add(size.adds);
        let taken = Self::add(&mut held, by, part, leave.over);
        if held.is_none() {
            self.forget(&key, &put);
        }
        taken
    }

    /// Adds `part` to what is `held`, which is given up by an error and over with the last part.
    fn add(held: &mut Option<Begun>, by: Actor, part: &NewPartOwned, over: Option<Mark>) -> Result<Taken, DataError> {
        // out of its place while it writes: a panic in here gives the file up too
        let mut begun = held.take().expect("the file was found");
        begun.writer.write(match &part.content {
            PartContentOwned::Bytes(bytes) => bytes,
            PartContentOwned::Text(text) => text.as_bytes(),
            PartContentOwned::Unknown(_) => return Err(DataError::Disk { why: DiskError::NoText }),
        })?;
        let next = begun.writer.written();
        if part.is_last {
            let entry = begun.writer.finish(by, over)?;
            begun.share.listed();
            return Ok(Taken { next, entry: Some(entry) });
        }
        *held = Some(begun);
        Ok(Taken { next, entry: None })
    }

    /// The file `key` names, begun anew by a part at 0.
    fn put(&self, key: &(u64, String), giver: Giver, part: &NewPartOwned) -> Result<Put, DataError> {
        let mut open = locked(&self.open);
        if part.at != Bytes::new(0) {
            return open.get(key).map(|slot| Arc::clone(&slot.put)).ok_or_else(|| not_next(Bytes::new(0)));
        }
        if !open.contains_key(key) {
            let own = open.keys().filter(|(connection, _)| *connection == key.0).count();
            let others = if giver.is_person {
                0
            } else {
                open.values().filter(|slot| !slot.is_a_persons).count()
            };
            let full = [(others, PUTS_MAX), (own, PUTS_OF_ONE_MAX)].into_iter().find(|(there, max)| there >= max);
            if let Some((_, max)) = full {
                return Err(DataError::Limit { limit: LimitError::TooMany { max: max as u32 } });
            }
        }
        let begun = Begun {
            writer: FileWriter::begin(&self.store, &key.1, part.replace)?,
            extent: Extent { whole: part.whole, fills_to: None },
            share: Share {
                all: Arc::clone(&self.tallies),
                of: giver.actor,
                unasked: Bytes::new(0),
                round: 0,
                is_let: false,
            },
        };
        let put = Arc::new(Mutex::new(Some(begun)));
        let slot = Slot { put: Arc::clone(&put), is_a_persons: giver.is_person };
        open.insert(key.clone(), slot);
        Ok(put)
    }

    /// Gives up the files of the connections that are not `there` any more: nothing of them is listed.
    pub fn end_gone(&self, there: impl Fn(u64) -> bool) {
        locked(&self.open).retain(|(connection, _), _| there(*connection));
    }

    /// Lets the file go, unless it was begun anew.
    fn forget(&self, key: &(u64, String), put: &Put) {
        let mut open = locked(&self.open);
        if open.get(key).is_some_and(|there| Arc::ptr_eq(&there.put, put)) {
            open.remove(key);
        }
    }
}

fn not_next(next: Bytes<u64>) -> DataError {
    DataError::Disk { why: DiskError::NotNext { next } }
}

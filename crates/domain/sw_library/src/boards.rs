//! What `library` answers of the pictures of boards (DEV-39): the app's own, and those in `files/boards/` of the
//! caller's project.
//!
//! A project's board goes before the app's of the same id. Reading one takes a disk and time, so it is done off the
//! caller's thread.

use crate::host::LibrarySession;
use std::sync::Arc;
use sw_capture::eventfull_store::Store;
use sw_library_api::{
    BOARD_PARTS_MAX, BOARD_PINS_PAGE_MAX, BOARDS_MAX, BoardDetailOwned, BoardInfoOwned, BoardOrigin, BoardPartInfoOwned, BoardPartKind,
    BoardPinOwned, BoardPinsPageOwned, ID_MAX, LibraryError, PinCarries, PinLiveOwned,
};
use sw_pcb::{BOARD_BYTES_MAX, Carries, Kind, Live, PICTURE_BYTES_MAX, Picture, Pin};
use sw_portwright::board;
use sw_session_host::host::blocking;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::{Bytes, Count};

/// What a command about boards answers.
type Reply<T> = Result<T, CallError<LibraryError>>;

/// The name of the thread that reads boards.
const TASK: &str = "sw-boards";
/// Where the boards of a project lie.
const FOLDER: &str = "files/boards";
/// The ending of a snapshot.
const SNAPSHOT: &str = ".board.toml";
/// The ending of the file with the names.
const NAMES: &str = ".picture.toml";
/// Most paths looked at in the folder: two files a board, and some more that are none.
const PATHS_MAX: u32 = 1_024;

const _: () = assert!(sw_pcb::PARTS_MAX <= BOARD_PARTS_MAX, "every part of a picture is listed");

/// A board that is there: whose it is, and its picture or why there is none.
struct Found {
    id: String,
    origin: BoardOrigin,
    picture: Result<Picture, String>,
}

/// The boards of the app and of the project of `session`, by their ids.
pub(crate) async fn list<S: LibrarySession>(session: &S) -> Reply<Vec<BoardInfoOwned>> {
    let store = store(session);
    let work = move || -> Vec<BoardInfoOwned> {
        let mut ids = ids(&store);
        if !ids.iter().any(|id| id == board::ID) {
            ids.push(board::ID.to_owned());
        }
        ids.sort_unstable();
        ids.truncate(BOARDS_MAX);
        ids.into_iter().filter_map(|id| find(&store, id)).map(|found| info(&found)).collect()
    };
    Ok(blocking(&**session.tasks(), TASK, work).await?)
}

/// The board `id` with the parts that stand out.
pub(crate) async fn detail<S: LibrarySession>(session: &S, id: String) -> Reply<BoardDetailOwned> {
    let (found, picture) = read(session, id).await?;
    let parts = picture.parts.iter().map(|part| BoardPartInfoOwned {
        reference: clipped(&part.reference),
        name: clipped(&part.name),
        about: clipped(&part.about),
        kind: match part.kind {
            Kind::Chip => BoardPartKind::Chip,
            Kind::Plug => BoardPartKind::Plug,
            Kind::Header => BoardPartKind::Header,
        },
    });
    let parts = MaxLen::new(parts.collect()).map_err(|why| Error::internal(format!("a board with too many parts: {why}")))?;
    Ok(BoardDetailOwned { info: found, parts })
}

/// The pins of `part` on the board `id` from the pin `from` on, or from the first.
pub(crate) async fn pins<S: LibrarySession>(session: &S, id: String, part: String, from: Option<String>) -> Reply<BoardPinsPageOwned> {
    let (_, picture) = read(session, id).await?;
    page(&picture, &part, from.as_deref()).ok_or(CallError::Api(LibraryError::UnknownPart))
}

/// One page of the pins of `part`; `None` where there is no such part, or no pin `from`.
fn page(picture: &Picture, part: &str, from: Option<&str>) -> Option<BoardPinsPageOwned> {
    let pins = &picture.part(part)?.pins;
    let start = match from {
        Some(from) => pins.iter().position(|pin| pin.number == from)?,
        None => 0,
    };
    let mut rest = pins.iter().skip(start);
    let page = rest.by_ref().take(BOARD_PINS_PAGE_MAX).map(told).collect();
    Some(BoardPinsPageOwned {
        pins: MaxLen::new(page).ok()?,
        next: rest.next().map(|pin| clipped(&pin.number)),
    })
}

fn told(pin: &Pin) -> BoardPinOwned {
    BoardPinOwned {
        number: clipped(&pin.number),
        name: clipped(&pin.name),
        about: clipped(&pin.about),
        net: pin.net.as_deref().map(clipped),
        carries: match pin.carries {
            Carries::Power => PinCarries::Power,
            Carries::Ground => PinCarries::Ground,
            Carries::Data => PinCarries::Data,
            Carries::Contract => PinCarries::Contract,
            Carries::Sideband => PinCarries::Sideband,
            Carries::Signal => PinCarries::Signal,
            Carries::Nothing => PinCarries::Nothing,
        },
        live: match &pin.live {
            None => PinLiveOwned::NotTold,
            Some(Live::Always) => PinLiveOwned::Always,
            Some(Live::With(property)) => PinLiveOwned::With { property: clipped(property) },
        },
    }
}

fn store<S: LibrarySession>(session: &S) -> Arc<Store> {
    Arc::clone(session.tapes().captures().store())
}

/// The board `id` as the list shows it, and its picture.
async fn read<S: LibrarySession>(session: &S, id: String) -> Reply<(BoardInfoOwned, Picture)> {
    let store = store(session);
    let found = blocking(&**session.tasks(), TASK, move || find(&store, id)).await?;
    let found = found.ok_or(CallError::Api(LibraryError::UnknownBoard))?;
    let info = info(&found);
    // the list tells why
    let picture = found.picture.ok().ok_or(CallError::Api(LibraryError::BadBoard))?;
    Ok((info, picture))
}

/// The ids of the boards of a project.
fn ids(store: &Store) -> Vec<String> {
    let paths = store.paths_below(FOLDER, None, Count::new(PATHS_MAX)).paths;
    let ids = paths.iter().filter_map(|path| path.strip_prefix(FOLDER)?.strip_prefix('/')?.strip_suffix(SNAPSHOT));
    // what lies in a folder below is not looked for, and neither is a name that no command can ask for
    ids.filter(|id| !id.is_empty() && !id.contains('/') && id.len() <= ID_MAX)
        .map(str::to_owned)
        .collect()
}

/// The board `id`: the project's, else the app's.
fn find(store: &Store, id: String) -> Option<Found> {
    let path = |ending: &str| format!("{FOLDER}/{id}{ending}");
    if !id.contains('/') && store.path_value(&path(SNAPSHOT)).is_some() {
        let picture = in_project(store, &path(SNAPSHOT), &path(NAMES));
        return Some(Found { id, origin: BoardOrigin::Project, picture });
    }
    (id == board::ID).then(|| Found {
        id,
        origin: BoardOrigin::App,
        picture: sw_pcb::read(board::SNAPSHOT, Some(board::NAMES)).map_err(|why| why.to_string()),
    })
}

fn in_project(store: &Store, snapshot: &str, names: &str) -> Result<Picture, String> {
    let snapshot = text(store, snapshot, BOARD_BYTES_MAX)?;
    let names = match store.path_value(names) {
        Some(_) => Some(text(store, names, PICTURE_BYTES_MAX)?),
        None => None,
    };
    sw_pcb::read(&snapshot, names.as_deref()).map_err(|why| why.to_string())
}

/// The text of the file at `path`, which may have `len_max` bytes.
fn text(store: &Store, path: &str, len_max: usize) -> Result<String, String> {
    let blob = sw_data::files::find(store, path).map_err(|why| format!("{path}: {why}"))?;
    if !usize::try_from(blob.len).is_ok_and(|len| len <= len_max) {
        return Err(format!("{path}: it is longer than {len_max} bytes"));
    }
    let mut bytes = Vec::new();
    while (bytes.len() as u64) < blob.len {
        let part = store.blob_at(&blob, Bytes::new(bytes.len() as u64)).map_err(|why| format!("{path}: {why}"))?;
        if part.is_empty() {
            return Err(format!("{path}: it ends before its length"));
        }
        bytes.extend(part);
    }
    String::from_utf8(bytes).map_err(|why| format!("{path}: {why}"))
}

fn info(found: &Found) -> BoardInfoOwned {
    let (name, about, trouble) = match &found.picture {
        Ok(picture) => (picture.name.as_str(), picture.about.as_str(), None),
        Err(why) => (found.id.as_str(), "", Some(clipped(why))),
    };
    BoardInfoOwned {
        id: clipped(&found.id),
        name: clipped(name),
        about: clipped(about),
        origin: found.origin,
        trouble,
    }
}

/// `text`, cut to the bound its field holds.
fn clipped<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(sw_actors::clipped(text, N)).expect("clipped to the bound")
}

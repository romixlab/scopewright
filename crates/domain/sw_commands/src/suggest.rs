//! `session.project.suggest_path`: a free path in the projects folder to save a session under (PLAT-8). The folder
//! is made, so a save dialog opens in it.
//!
//! The name is the first opened file's, else the first device role's, with the date in UTC: `pw0-2026-12-17.wwt`.
//! A name the person gave the session ([Session::rename_to]) is used as it is. A name taken already gets a number: `pw0-2026-12-17-2.wwt`.

use crate::lock::locked;
use crate::process::Process;
use crate::project::{self, EXTENSION, NO_FILES};
use crate::state::Session;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use sw_api_types::RunId;
use sw_capture::eventfull_store::Store;
use sw_capture::project_file;
use sw_session::{RunKind, Tape};
use sw_session_api::{PROJECT_PATH_MAX, ProjectPathOwned, SessionError};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;
use ww_si::exact_units::{Rounding, prefix::One, units::Day};
use ww_si::{Days, Secs};

/// The name of a session with neither a file nor a device.
const NAMELESS: &str = "session";
/// How many numbered names are tried before the suggestion gives up.
const TRIES_MAX: u32 = 99;

/// A free path in the projects folder for `session`: see the module.
pub(crate) fn path(process: &Process, session: &Session) -> Result<ProjectPathOwned, CallError<SessionError>> {
    let folders = locked(&process.folders).clone().ok_or_else(|| Error::unavailable(NO_FILES))?;
    let folder = folders.projects();
    // A save dialog opens in the folder only once it is there: elsewhere Windows opens the last folder it used.
    std::fs::create_dir_all(&folder).map_err(|error| project::io("made", &error))?;
    let stem = session.given_name().unwrap_or_else(|| format!("{}-{}", first_name(process, session), today()));
    let free = free(&folder, &stem).ok_or_else(|| project::io("named", &std::io::Error::other("every numbered name is taken")))?;
    let text = free.to_str().ok_or_else(|| Error::internal("the projects folder's path is not text"))?;
    let text = MaxLen::<String, PROJECT_PATH_MAX>::new(text.to_owned())
        .map_err(|_too_long| Error::internal(format!("the path {text} is longer than {PROJECT_PATH_MAX} bytes")))?;
    Ok(ProjectPathOwned(text))
}

/// The first opened file's name without its extension, else the first role a tape recorded, mounted or bound,
/// else [NAMELESS].
fn first_name(process: &Process, session: &Session) -> String {
    let tapes = session.tapes();
    let runs = || tapes.list().iter().flat_map(Tape::runs);
    let store = tapes.captures().store();
    let file = runs().filter(|run| run.kind() == RunKind::File).find_map(|run| file_of(store, run.id()));
    let recorded = || runs().find_map(|run| run.devices().first().map(|device| device.source.role.clone()));
    let mounted = || process.devices.role(0);
    let bound = || locked(&process.roles).first_role().map(str::to_owned);
    file.or_else(recorded).or_else(mounted).or_else(bound).unwrap_or_else(|| NAMELESS.to_owned())
}

/// The name without its extension of the sound file opened as `run`; `None` for a run the store cannot describe.
fn file_of(store: &Store, run: RunId) -> Option<String> {
    let described = store.described(run).ok()?;
    let sound = described.tracks.values().find(|def| def.label == sw_sound::LABEL)?;
    let file = sound.dimensions.iter().find(|dimension| dimension.name == sw_sound::FILE)?;
    let name = Path::new(&file.value);
    Some(name.file_stem().map_or_else(|| file.value.clone(), |stem| stem.to_string_lossy().into_owned()))
}

/// `folder/stem.wwt`, or the first of `stem-2.wwt` to `stem-99.wwt` free with its folder of files; one that cannot
/// be looked up counts as taken.
fn free(folder: &Path, stem: &str) -> Option<PathBuf> {
    let named = |name: String| folder.join(name).with_extension(EXTENSION);
    std::iter::once(named(stem.to_owned()))
        .chain((2..=TRIES_MAX).map(|n| named(format!("{stem}-{n}"))))
        .find(|path| project_file::is_free(path).is_ok_and(|free| free))
}

/// Today's date in UTC: `2026-12-17`.
fn today() -> String {
    let since = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let (year, month, day) = civil(days(Secs::new(since.as_secs())));
    format!("{year:04}-{month:02}-{day:02}")
}

/// The whole days in `since`.
fn days(since: Secs<u64>) -> Days<i64> {
    since
        .convert_rounded::<Day, One, i64>(Rounding::Floor)
        .expect("u64::MAX seconds in days fit an i64")
}

/// The date `days` after 1970-01-01, by Howard Hinnant's `civil_from_days`.
fn civil(days: Days<i64>) -> (i64, u32, u32) {
    let z = days.get() + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = u32::try_from(doy - (153 * mp + 2) / 5 + 1).unwrap_or(1);
    let month = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).unwrap_or(1);
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::{civil, days};
    use ww_si::{Days, Secs};

    #[test]
    fn days_since_1970_are_a_civil_date() {
        assert_eq!(civil(Days::new(0)), (1970, 1, 1));
        assert_eq!(civil(Days::new(20_804)), (2026, 12, 17));
        assert_eq!(civil(Days::new(11_016)), (2000, 2, 29));
    }

    #[test]
    fn seconds_count_the_whole_days_in_them() {
        assert_eq!(days(Secs::new(0)), Days::new(0));
        assert_eq!(days(Secs::new(20_804 * 86_400 + 43_200)), Days::new(20_804));
        assert_eq!(days(Secs::new(u64::MAX)).get(), i64::try_from(u64::MAX / 86_400).expect("fits"));
    }
}

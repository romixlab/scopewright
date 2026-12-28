//! The start page this PC keeps (SCR-13): which one is chosen, in the settings, and the person's own text, a file beside the
//! window's state. No project has a part in it.

use crate::settings::Shared;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use sw_commands::{Commands, StartKeeper};
use sw_script_api::{SCRIPT_TEXT_MAX, StartChoiceOwned, StartPageOwned, StartPlays as Told};
use sw_settings::StartPlays;
use sw_timeline_ui::StartShows;
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;

/// The file of the person's own text.
const TEXT_FILE: &str = "start-page.rhai";
/// The file that counts the starts with the own page that did not reach a working window.
const STARTS_FILE: &str = "start-page.starts";
/// After so many of them the plain page shows.
const FAILED_STARTS_MAX: usize = 2;
/// How long a window draws before its start counts as good: the page plays by then.
const GOOD_AFTER: f64 = 5.0;

/// The start page of this PC.
pub(crate) struct Kept {
    settings: Shared,
    folder: PathBuf,
    held: Mutex<Held>,
    /// Wakes the window that tells the others.
    wake: Box<dyn Fn() + Send + Sync>,
}

/// What it holds in memory, so that no frame reads a file.
struct Held {
    /// The own text, or why it cannot be read.
    own: Result<Option<Arc<str>>, String>,
    /// Why the own page does not play.
    why: Option<String>,
    /// This start is counted until its window works.
    is_counted: bool,
}

impl Kept {
    /// The start page kept in `folder` and `settings`, read once. With the own page chosen this start counts as failed until
    /// [Self::reached].
    pub(crate) fn open(settings: Shared, folder: PathBuf, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let own = read(&folder.join(TEXT_FILE)).map_err(|error| format!("its text cannot be read: {error}"));
        let mut held = Held { why: own.as_ref().err().cloned(), own, is_counted: false };
        let plays = settings.layered().settings().start.plays();
        if plays == StartPlays::Own && held.why.is_none() {
            let starts = folder.join(STARTS_FILE);
            // a byte for each; one that cannot be read or written guards nothing and stops no start
            let failed = std::fs::metadata(&starts).map_or(0, |file| usize::try_from(file.len()).unwrap_or(usize::MAX));
            if failed >= FAILED_STARTS_MAX {
                held.why = Some(format!("the last {FAILED_STARTS_MAX} starts with it did not reach a working window"));
            } else {
                held.is_counted = sw_paths::write_private(&starts, &"x".repeat(failed + 1)).is_ok();
            }
        }
        Self { settings, folder, held: Mutex::new(held), wake: Box::new(wake) }
    }

    /// The window has drawn for `drawn` seconds: past [GOOD_AFTER] this start was a good one.
    pub(crate) fn reached(&self, drawn: f64) {
        if drawn < GOOD_AFTER || !std::mem::take(&mut self.held().is_counted) {
            return;
        }
        self.forget_starts();
    }

    /// What the windows show, with `plays` chosen in the settings.
    pub(crate) fn shows(&self, plays: StartPlays, commands: &Commands) -> StartShows {
        let held = self.held();
        StartShows {
            plays,
            own: held.own.as_ref().ok().cloned().flatten(),
            shipped: None,
            held: held.why.clone(),
            no_scripts: commands.no_scripts(),
        }
    }

    fn held(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn forget_starts(&self) {
        // one that stays only shows the plain page once more, with its reason
        std::fs::remove_file(self.folder.join(STARTS_FILE)).ok();
    }
}

impl StartKeeper for Kept {
    fn page(&self) -> Result<StartPageOwned, Error> {
        let plays = match self.settings.layered().settings().start.plays() {
            StartPlays::Shipped => Told::Shipped,
            StartPlays::Own => Told::Own,
            StartPlays::Plain => Told::Plain,
        };
        let own = self.held().own.clone().map_err(Error::unavailable)?;
        let own = own.map(|text| MaxLen::new(text.to_string())).transpose();
        let own = own.map_err(|too_long| Error::unavailable(too_long.to_string()))?;
        Ok(StartPageOwned { plays, own })
    }

    fn keep(&self, page: StartChoiceOwned) -> Result<(), Error> {
        let plays = match page {
            StartChoiceOwned::Shipped => StartPlays::Shipped,
            StartChoiceOwned::Plain => StartPlays::Plain,
            StartChoiceOwned::Own(text) => {
                let file = self.folder.join(TEXT_FILE);
                sw_paths::write_private(&file, text.as_str()).map_err(|error| Error::unavailable(format!("not kept: {error}")))?;
                self.held().own = Ok(Some(text.as_str().into()));
                StartPlays::Own
            }
            StartChoiceOwned::Unknown(_) => return Err(Error::unavailable("this app does not know that start page")),
        };
        self.settings
            .choose_start(plays)
            .map_err(|error| Error::unavailable(format!("not chosen: {error}")))?;
        // the person chose it anew: starts that failed before are over
        self.held().why = None;
        self.forget_starts();
        (self.wake)();
        Ok(())
    }
}

/// The text of `file`; `None` when there is no file.
fn read(file: &Path) -> io::Result<Option<Arc<str>>> {
    let opened = match std::fs::File::open(file) {
        Ok(opened) => opened,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut text = String::new();
    let most = u64::try_from(SCRIPT_TEXT_MAX).unwrap_or(u64::MAX).saturating_add(1);
    opened.take(most).read_to_string(&mut text)?;
    if text.len() > SCRIPT_TEXT_MAX {
        return Err(io::Error::new(io::ErrorKind::InvalidData, format!("it is longer than {SCRIPT_TEXT_MAX} bytes")));
    }
    Ok(Some(text.into()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Layered, Sources};
    use vc_settings::Files;

    /// The settings of a person whose file is in `folder`.
    fn settings(folder: &Path) -> Shared {
        let files = Files { user: Some(folder.join("scopewright.toml")), ..Files::default() };
        let tool = || sw_settings::tool("0.0.0");
        Shared::new(Layered::load(tool(), Sources::new(&tool(), files, |_| None, Vec::new())))
    }

    fn open(folder: &Path) -> Kept {
        Kept::open(settings(folder), folder.to_owned(), || {})
    }

    fn own(text: &str) -> StartChoiceOwned {
        StartChoiceOwned::Own(MaxLen::new(text.to_owned()).expect("short"))
    }

    #[test]
    fn the_own_text_stays_while_another_page_is_chosen_and_after_a_restart() {
        let folder = tempfile::tempdir().expect("a folder");
        let kept = open(folder.path());
        assert_eq!(kept.page().expect("readable"), StartPageOwned { plays: Told::Shipped, own: None });
        kept.keep(own("view.get();")).expect("kept");
        kept.keep(StartChoiceOwned::Plain).expect("chosen");
        let page = open(folder.path()).page().expect("readable");
        assert_eq!(page.plays, Told::Plain);
        assert_eq!(page.own.as_ref().map(|own| own.as_ref()), Some("view.get();"));
    }

    #[test]
    fn the_switch_of_an_older_version_does_not_keep_a_page_chosen_now_from_playing() {
        let folder = tempfile::tempdir().expect("a folder");
        std::fs::write(folder.path().join("scopewright.toml"), "[start]\ndemo_loop = false\n").expect("written");
        let kept = open(folder.path());
        assert_eq!(kept.page().expect("readable").plays, Told::Plain);
        kept.keep(StartChoiceOwned::Shipped).expect("chosen");
        assert_eq!(open(folder.path()).page().expect("readable").plays, Told::Shipped);
    }

    #[test]
    fn after_two_starts_without_a_working_window_the_own_page_is_held() {
        let folder = tempfile::tempdir().expect("a folder");
        open(folder.path()).keep(own("view.get();")).expect("kept");
        let why = |kept: &Kept| kept.held().why.clone();
        assert_eq!(why(&open(folder.path())), None, "the first start that fails");
        assert_eq!(why(&open(folder.path())), None, "the second");
        let third = open(folder.path());
        assert!(why(&third).is_some_and(|why| why.contains("did not reach a working window")));
        third.keep(own("view.get();")).expect("kept");
        let next = open(folder.path());
        assert_eq!(why(&next), None, "the person chose it again");
        next.reached(GOOD_AFTER);
        assert!(!folder.path().join(STARTS_FILE).exists(), "a good start counts for nothing");
    }
}

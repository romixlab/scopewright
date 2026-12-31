//! Which list of withdrawn programs counts (DATA-23): the one with the highest number of the one that came with the app, the
//! one kept on this PC and the one an update check brought. None counts without a signature by one of the app's keys.
//!
//! The one kept is a file beside the list of allowed programs: when it was last refreshed, the list and its signature. It is
//! checked again each time it is read, so nobody can write one there that Scopewright did not sign. Every Scopewright of the
//! person reads it anew once it changes.

use crate::change::TURN_MAX;
use crate::known::Barred;
use crate::places::{Places, lock_list, put_aside, read_known, read_withdrawn, write_withdrawn};
use crate::seen::{Mark, mark};
use crate::signed::ModuleKeys;
use crate::withdrawn::{ListNumber, WithdrawnList};
use eventfull_module_host::ModuleHash;
use std::io;
use std::sync::{Arc, Mutex};
use sw_session_host::lock::locked;
use ww_si::Nanos;

/// What the first line of the kept file begins with, before the time in nanoseconds since 1970.
const REFRESHED: &str = "refreshed ";
/// The line between the list and its signature.
const BETWEEN: &str = "\nsignature\n";

/// A list of withdrawn programs and its signature, as texts nobody checked.
#[derive(Clone, Copy, Debug)]
pub struct WithdrawnTexts<'a> {
    /// The list.
    pub list: &'a str,
    /// The text of its minisign file.
    pub signature: &'a str,
}

/// What the page says of the list of withdrawn programs itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WithdrawnState {
    /// The number of the list in use; `None` where there is none.
    pub number: Option<ListNumber>,
    /// When an update check last brought it, after the Unix epoch; `None` where none did.
    pub refreshed: Option<Nanos<i64>>,
    /// Why another list does not count, for the person.
    pub notice: Option<String>,
}

/// A list whose signature fits, with the texts it came as.
#[derive(Clone)]
struct Good {
    list: Arc<WithdrawnList>,
    text: String,
    signature: String,
}

impl Good {
    /// The kept file of it, `refreshed` then.
    fn to_file(&self, refreshed: Nanos<i64>) -> String {
        // the list ends with a line feed, with which the line between begins
        let list = self.text.trim_end_matches('\n');
        format!("{REFRESHED}{}\n{list}{BETWEEN}{}", refreshed.get(), self.signature)
    }
}

/// What is known of the lists.
#[derive(Default)]
struct Held {
    best: Option<Good>,
    refreshed: Option<Nanos<i64>>,
    /// The kept file as it was last read.
    mark: Option<Mark>,
    /// Why the list that came with the app does not count.
    own: Option<String>,
    /// Why the kept one does not.
    kept: Option<String>,
    /// Why the last one an update check brought does not.
    brought: Option<String>,
}

impl Held {
    fn number(&self) -> Option<ListNumber> {
        self.best.as_ref().map(|good| good.list.number())
    }

    /// Takes `good` where its number is higher than that of the one held.
    fn raise(&mut self, good: Good) {
        if self.number() < Some(good.list.number()) {
            self.best = Some(good);
        }
    }

    /// Takes `good`, which an update check brought at `now`, or says why not. Whether it is another list than the one held.
    fn refresh(&mut self, good: Good, now: Nanos<i64>) -> Result<bool, String> {
        let new = good.list.number();
        let is_new = match &self.best {
            Some(best) if best.list.number() > new => return Err(format!("it is older than the one here, number {new}")),
            Some(best) if best.list == good.list => false,
            Some(best) if best.list.number() == new => {
                return Err(format!("it is not the one here, though it has the same number, {new}"));
            }
            _ => true,
        };
        self.raise(good);
        self.refreshed = Some(now);
        Ok(is_new)
    }
}

/// The lists of withdrawn programs, and which of them counts.
pub(crate) struct Withdrawals {
    places: Places,
    keys: Option<ModuleKeys>,
    held: Mutex<Held>,
}

impl Withdrawals {
    /// The list that came with the app, `own`, and the one kept in `places`, each checked with `keys`.
    pub(crate) fn new(places: Places, keys: Option<ModuleKeys>, own: Option<(String, String)>) -> Self {
        let mut held = Held::default();
        if let Some((list, signature)) = own {
            match good(keys.as_ref(), WithdrawnTexts { list: &list, signature: &signature }) {
                Ok(good) => held.best = Some(good),
                Err(why) => held.own = Some(format!("The list of withdrawn programs that came with Scopewright does not count: {why}.")),
            }
        }
        Self { places, keys, held: Mutex::new(held) }
    }

    /// The list that counts now, also where another Scopewright of the person just wrote a newer one.
    pub(crate) fn now(&self) -> Option<Arc<WithdrawnList>> {
        let mut held = locked(&self.held);
        self.read(&mut held);
        held.best.as_ref().map(|good| Arc::clone(&good.list))
    }

    /// The list that counts now, beside what the person knows of the programs in it.
    pub(crate) fn barred(&self) -> Barred {
        self.now()
            .map_or_else(Barred::default, |list| Barred { list: Some(list), known: read_known(&self.places) })
    }

    /// Whether the program of `hash` must not run now: it is withdrawn, and the person did not allow it since.
    pub(crate) fn bars(&self, hash: &ModuleHash) -> bool {
        // what the person knows is read only for a program of the list: a program that runs is judged again and again
        self.now().is_some_and(|list| list.of(hash).is_some()) && self.barred().bars(hash)
    }

    /// What the page says, without a look at the disk.
    pub(crate) fn state(&self) -> WithdrawnState {
        let held = locked(&self.held);
        let notices: Vec<&str> = [&held.own, &held.kept, &held.brought].into_iter().flatten().map(String::as_str).collect();
        WithdrawnState {
            number: held.number(),
            refreshed: held.refreshed,
            notice: (!notices.is_empty()).then(|| notices.join("\n")),
        }
    }

    /// Reads the kept file again where it changed. A list there counts only with a higher number than the one held.
    fn read(&self, held: &mut Held) {
        let now = mark(self.places.withdrawn());
        if held.mark.as_ref() == Some(&now) {
            return;
        }
        held.mark = Some(now);
        let kept = read_withdrawn(&self.places).map_err(|error| format!("it is not read: {error}"));
        let kept = kept.and_then(|text| text.map(|text| self.kept(&text)).transpose());
        held.kept = match kept {
            Ok(None) => None,
            Ok(Some((refreshed, good))) => {
                held.raise(good);
                held.refreshed = held.refreshed.max(Some(refreshed));
                None
            }
            Err(why) => Some(format!(
                "The list of withdrawn programs kept on this PC does not count: {why}. Scopewright goes on with {}.",
                held.number().map_or_else(|| "none".to_owned(), |number| format!("list number {number}"))
            )),
        };
    }

    /// What the kept file `text` holds, and when it was refreshed.
    fn kept(&self, text: &str) -> Result<(Nanos<i64>, Good), String> {
        let parts = text.split_once('\n').and_then(|(first, rest)| {
            let refreshed = first.strip_prefix(REFRESHED)?.parse().ok()?;
            let (list, signature) = rest.split_once(BETWEEN)?;
            Some((Nanos::new(refreshed), format!("{list}\n"), signature))
        });
        let (refreshed, list, signature) = parts.ok_or("it is damaged")?;
        Ok((refreshed, good(self.keys.as_ref(), WithdrawnTexts { list: &list, signature })?))
    }

    /// Takes the list that an update check brought at `now`, and keeps it. One that does not count changes nothing, and
    /// [Self::state] says why. Whether another list counts now. It may wait [TURN_MAX] for another Scopewright.
    pub(crate) fn take(&self, texts: WithdrawnTexts<'_>, now: Nanos<i64>) -> bool {
        let brought = good(self.keys.as_ref(), texts);
        // held while the file is read and written, so that no other Scopewright puts an older one in between
        let turn = lock_list(&self.places, TURN_MAX);
        let mut held = locked(&self.held);
        self.read(&mut held);
        let taken = brought.and_then(|good| held.refresh(good, now));
        held.brought = taken.as_ref().err().map(|why| {
            let here = held
                .number()
                .map_or_else(|| "There is none here yet".to_owned(), |number| format!("Number {number} stays in use"));
            format!("The list of withdrawn programs that the update check brought does not count: {why}. {here}.")
        });
        let Ok(is_new) = taken else { return false };
        let file = held.best.as_ref().map(|good| good.to_file(now));
        // a window that shows the state must not wait for the disk
        drop(held);
        if let Err(error) = turn.and_then(|_turn| self.write(file.as_deref())) {
            let why = format!("The new list of withdrawn programs is not kept, so it counts until Scopewright ends: {error}.");
            locked(&self.held).kept = Some(why);
        }
        is_new
    }

    /// Writes `file` as the kept one. Whoever calls holds the turn.
    fn write(&self, file: Option<&str>) -> io::Result<()> {
        // judged before the write, which makes the folder private
        put_aside(&self.places)?;
        file.map_or(Ok(()), |file| write_withdrawn(&self.places, file))
    }
}

/// The list of `texts`, where it is signed by one of `keys`.
fn good(keys: Option<&ModuleKeys>, texts: WithdrawnTexts<'_>) -> Result<Good, String> {
    let keys = keys.ok_or("this build of Scopewright has no key to check it with")?;
    let list = keys.withdrawn(texts.list, texts.signature)?;
    Ok(Good {
        list: Arc::new(list),
        text: texts.list.to_owned(),
        signature: texts.signature.to_owned(),
    })
}

//! A change of what the person allowed: which way it goes, and how it is written into the files.

use crate::places::{Places, lock_list, put_aside, read_known, read_list, read_switched, write_known, write_list, write_switched};
use crate::switched::Turn;
use crate::withdrawals::Withdrawals;
use crate::withdrawn::Withdrawal;
use core::time::Duration;
use eventfull_module_host::{AllowList, KeptList, ModuleHash};
use std::io;

/// How long a change waits for its turn while another Scopewright changes the list.
pub(crate) const TURN_MAX: Duration = Duration::from_secs(2);

/// Why a program is not allowed where something else is known of it than the person saw.
pub(crate) const NOT_AS_SHOWN: &str =
    "Nothing changed: what you allowed of this program is no longer what it was when you were asked. Look again, then answer anew.";

/// What waits for the look that runs.
pub(crate) enum Waiting {
    Change(Change),
    /// Another list of withdrawn programs counts: what was found is judged by it.
    Judge,
}

/// The program that the person answered about.
pub(crate) struct Asked {
    pub(crate) hash: ModuleHash,
    /// Why it was withdrawn, as they read it before they answered.
    pub(crate) withdrawn: Option<Withdrawal>,
}

/// A change of what the person allowed.
pub(crate) struct Change {
    pub(crate) way: Way,
    pub(crate) make: Make,
    /// The module whose signatures the person turns on or off with it.
    pub(crate) turned: Option<(String, Turn)>,
    /// The program it allows, where it allows one.
    pub(crate) asked: Option<Asked>,
}

/// Makes a change in the list, or says why not.
pub(crate) type Make = Box<dyn FnOnce(&mut AllowList) -> Result<(), String> + Send>;

/// Which way a change goes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Way {
    /// It lets a program do more: only in its turn.
    Gives,
    /// It lets a program do less: also where the turn does not come.
    Takes,
}

impl Change {
    /// Changes the list in `places`, where the programs of `withdrawals` were withdrawn; what the person has to know where that
    /// is not all.
    pub(crate) fn write(self, places: &Places, withdrawals: &Withdrawals) -> Result<(), String> {
        let turn = lock_list(places, TURN_MAX);
        let (turn, notice) = match (turn, self.way) {
            (Ok(turn), _) => (Some(turn), None),
            (Err(error), Way::Gives) => return Err(not_written(&error)),
            (Err(error), Way::Takes) => (None, Some(format!("Taken back, but look again whether it stays so: {error}"))),
        };
        if turn.is_some() {
            put_aside(places).map_err(|e| not_written(&e))?;
        }
        // a list that arrived while the question was open: the person did not read of it
        let is_as_shown = |asked: &Asked| withdrawals.now().and_then(|list| list.of(&asked.hash).cloned()) == asked.withdrawn;
        if !self.asked.as_ref().is_none_or(is_as_shown) {
            return Err(NOT_AS_SHOWN.to_owned());
        }
        self.write_files(places)?;
        drop(turn);
        notice.map_or(Ok(()), Err)
    }

    /// Changes the files in `places`: first what the person turned, then the list, then that they know of the withdrawal.
    /// Without the last the program stays withdrawn.
    fn write_files(self, places: &Places) -> Result<(), String> {
        // the file as it is now: another Scopewright may have changed it
        let KeptList { mut list, .. } = read_list(places)?;
        (self.make)(&mut list)?;
        if let Some((module, turn)) = &self.turned {
            let mut switched = read_switched(places)?;
            switched.turn(module, *turn);
            write_switched(places, &switched).map_err(|e| not_written(&e))?;
        }
        let is_turned = self.turned.is_some();
        write_list(places, &list).map_err(|e| {
            if is_turned {
                format!("It is turned, but what you answered about it before is still in the list: {e}")
            } else {
                not_written(&e)
            }
        })?;
        let before = read_known(places);
        let mut known = before.clone();
        known.keep_listed(&list.to_text());
        if let Some(Asked { hash, withdrawn: Some(withdrawal) }) = &self.asked {
            known.allow(hash, withdrawal);
        }
        if known == before {
            return Ok(());
        }
        write_known(places, &known)
            .map_err(|e| format!("The list is written, but not what you know of withdrawn programs, so one may ask you again: {e}"))
    }
}

/// What the person reads where a change is not made because of `error`.
fn not_written(error: &io::Error) -> String {
    format!("Nothing changed, the list of allowed programs is not written: {error}")
}

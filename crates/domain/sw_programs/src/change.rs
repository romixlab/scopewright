//! A change of what the person allowed: which way it goes, and how it is written into the files.

use crate::places::{Places, lock_list, put_aside, read_list, read_switched, write_list, write_switched};
use crate::switched::Turn;
use core::time::Duration;
use eventfull_module_host::{AllowList, KeptList};
use std::io;

/// How long a change waits for its turn while another Scopewright changes the list.
pub(crate) const TURN_MAX: Duration = Duration::from_secs(2);

/// A change of what the person allowed.
pub(crate) struct Change {
    pub(crate) way: Way,
    pub(crate) make: Make,
    /// The module whose signatures the person turns on or off with it.
    pub(crate) turned: Option<(String, Turn)>,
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
    /// Changes the list in `places`; what the person has to know where that is not all.
    pub(crate) fn write(self, places: &Places) -> Result<(), String> {
        let turn = lock_list(places, TURN_MAX);
        let (turn, notice) = match (turn, self.way) {
            (Ok(turn), _) => (Some(turn), None),
            (Err(error), Way::Gives) => return Err(not_written(&error)),
            (Err(error), Way::Takes) => (None, Some(format!("Taken back, but look again whether it stays so: {error}"))),
        };
        if turn.is_some() {
            put_aside(places).map_err(|e| not_written(&e))?;
        }
        self.write_files(places)?;
        drop(turn);
        notice.map_or(Ok(()), Err)
    }

    /// Changes the files in `places`: first what the person turned, then the list.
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
        })
    }
}

/// What the person reads where a change is not made because of `error`.
fn not_written(error: &io::Error) -> String {
    format!("Nothing changed, the list of allowed programs is not written: {error}")
}

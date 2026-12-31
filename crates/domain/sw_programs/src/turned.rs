//! What the app and the person do with the programs signed by Scopewright (DATA-23): the keys that count, a module turned off or
//! on, and the one line that says that a program is in use. None of it is a command.

use crate::change::{Change, Make, TURN_MAX, Way};
use crate::judge::ProgramRow;
use crate::places::{Places, lock_list, put_aside, read_switched, write_switched};
use crate::signed::ModuleKeys;
use crate::switched::Turn;
use crate::words::in_use_now;
use crate::{Programs, Work};
use eventfull_module_host::{AllowList, PersonsAct};
use std::sync::Arc;
use sw_session_host::lock::locked;

impl Programs {
    /// Takes `keys` as those whose signatures allow a program. Called once, before [Self::use_programs]; without it none does.
    pub fn trust(&self, keys: ModuleKeys) {
        // the first ones stay: a build has one pair
        self.kept.keys.set(keys).ok();
    }

    /// A line for each signed program that came into use, once each, for the window that shows them to the person.
    pub fn take_news(&self) -> Vec<String> {
        core::mem::take(&mut *locked(&self.kept.news))
    }

    /// Turns off the signatures of `module`, also of its later versions and in every Scopewright of the person, from its next
    /// start on. What the list allowed of it goes too, so that it stops: it is new again.
    pub fn turn_off(self: &Arc<Self>, module: String) {
        self.turn(Way::Takes, module, Turn::Off);
    }

    /// Lets the signatures of `module` allow it again, all it asks for, by the person's act. What they answered about it before
    /// is forgotten: a refusal would count more than the signature.
    pub fn turn_on(self: &Arc<Self>, _: PersonsAct, module: String) {
        self.turn(Way::Gives, module, Turn::On);
    }

    fn turn(self: &Arc<Self>, way: Way, module: String, turn: Turn) {
        let forgotten = module.clone();
        let make: Make = Box::new(move |list: &mut AllowList| {
            list.forget(&forgotten);
            Ok(())
        });
        self.make(Change { way, make, turned: Some((module, turn)) });
    }

    /// Notes for the person each signed program that is in use and that they were not told of. Once in all: what was told is
    /// kept, in the turn that every Scopewright takes. Where it can't be, a later look tells. Whether there is something new.
    pub(crate) fn tell_signed(&self, places: &Places) -> bool {
        let rows = Arc::clone(&locked(&self.kept.shown).programs);
        let is_used = |row: &&ProgramRow| row.is_by_signature() && Work::ALL.into_iter().any(|work| row.is_in_use(work));
        let used = rows.iter().filter(is_used).filter_map(|row| row.module.as_ref().ok());
        let used: Vec<_> = used.map(|(file, _)| &file.shape).collect();
        // looked at first without the turn, which nearly every look can do without
        let is_new = read_switched(places).is_ok_and(|switched| used.iter().any(|shape| !switched.is_told(&shape.module)));
        if !is_new {
            return false;
        }
        let Ok(_turn) = lock_list(places, TURN_MAX) else {
            return false;
        };
        if !matches!(put_aside(places), Ok(false)) {
            return false;
        }
        let Ok(mut switched) = read_switched(places) else {
            return false;
        };
        let new = used.into_iter().filter(|shape| !switched.is_off(&shape.module) && switched.tell(&shape.module));
        let news: Vec<String> = new.map(|shape| in_use_now(&shape.label)).collect();
        if news.is_empty() || write_switched(places, &switched).is_err() {
            return false;
        }
        locked(&self.kept.news).extend(news);
        true
    }
}

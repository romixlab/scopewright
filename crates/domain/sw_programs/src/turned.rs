//! What the app and the person do with the programs signed by Scopewright (DATA-23): the keys that count, the list of withdrawn
//! programs, a module turned off or on, and the one line that says that a program is in use or withdrawn. None of it is a command.

use crate::change::{Change, Make, TURN_MAX, Way};
use crate::judge::ProgramRow;
use crate::places::{Places, lock_list, put_aside, read_known, read_switched, write_known, write_switched};
use crate::signed::{ModuleKeys, Signature};
use crate::switched::Turn;
use crate::withdrawals::WithdrawnTexts;
use crate::words::{in_use_now, withdrawn_now};
use crate::{Programs, Work};
use eventfull_module_host::{AllowList, PersonsAct, Standing};
use std::sync::Arc;
use sw_session_host::lock::locked;
use ww_si::Nanos;

impl Programs {
    /// Takes `keys` as those whose signatures allow a program. Called once, before [Self::use_programs]; without it none does.
    pub fn trust(&self, keys: ModuleKeys) {
        // the first ones stay: a build has one pair
        self.kept.keys.set(keys).ok();
    }

    /// Takes the list of withdrawn programs that the app itself carries. Called once, before [Self::use_programs].
    pub fn carry_withdrawn(&self, texts: WithdrawnTexts<'_>) {
        // the first one stays: a build has one
        self.kept.withdrawn.set((texts.list.to_owned(), texts.signature.to_owned())).ok();
    }

    /// Takes the list of withdrawn programs that an update check brought. One that is not signed, damaged or older changes
    /// nothing, and the page says so. A program that it names ends within a second or two, here and in every Scopewright of the
    /// person. It writes a file, so never call it on the thread of a window. Nothing before [Self::use_programs].
    pub fn refresh_withdrawn(self: &Arc<Self>, texts: WithdrawnTexts<'_>) {
        let Some(host) = self.kept.host.get() else { return };
        let clock = &host.process.clock;
        let now = Nanos::new(clock.wall_zero().0.saturating_add(clock.now().raw()));
        if host.withdrawals.take(texts, now) {
            self.judge_again();
        }
    }

    /// A line for each program that came into use by its signature or was withdrawn, once each, for the window that shows them
    /// to the person.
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
        self.make(Change { way, make, turned: Some((module, turn)), asked: None });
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

    /// Notes for the person each program that Scopewright withdrew and that their answer or its signature allowed before, once
    /// in all, as [Self::tell_signed]. Whether there is something new.
    pub(crate) fn tell_withdrawn(&self, places: &Places) -> bool {
        let rows = Arc::clone(&locked(&self.kept.shown).programs);
        let is_stopped = |row: &&ProgramRow| {
            let is_listed = matches!(row.listed, Some(Standing::Allowed(_) | Standing::Lacking { .. }));
            row.is_barred() && (is_listed || matches!(row.signature, Signature::Fits(_)))
        };
        let barred: Vec<_> = rows
            .iter()
            .filter(is_stopped)
            .filter_map(|row| Some((&row.module.as_ref().ok()?.0, &row.withdrawn.as_ref()?.what)))
            .collect();
        // looked at first without the turn, as most looks find nothing
        let known = read_known(places);
        if barred.iter().all(|(file, what)| known.is_told(&file.hash, what)) {
            return false;
        }
        let Ok(_turn) = lock_list(places, TURN_MAX) else {
            return false;
        };
        if !matches!(put_aside(places), Ok(false)) {
            return false;
        }
        let mut known = read_known(places);
        let new = barred.into_iter().filter(|(file, what)| known.tell(&file.hash, what));
        let news: Vec<String> = new.map(|(file, what)| withdrawn_now(&file.shape.label, what)).collect();
        if news.is_empty() || write_known(places, &known).is_err() {
            return false;
        }
        locked(&self.kept.news).extend(news);
        true
    }
}

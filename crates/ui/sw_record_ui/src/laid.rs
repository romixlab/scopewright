//! The layouts of tracks the person asked for and the session's list does not hold yet. The panel shows them at once,
//! so the next click builds on the last one. An input has one command on its way at a time, so none overtakes another.

use crate::model::{Key, Shown};
use std::collections::BTreeMap;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_session_api::TakeLayoutOwned;

/// The layouts asked for, by input.
#[derive(Debug, Default)]
pub(crate) struct Laid(BTreeMap<Key, Asked>);

/// The layout an input was asked to have.
#[derive(Debug)]
struct Asked {
    input: SourceRefOwned,
    layout: TakeLayoutOwned,
    at: Step,
}

/// How far a layout came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Its command is on its way.
    Sent,
    /// An older layout's command is on its way; this one follows it.
    Waits,
    /// The session took it. A read that runs may have begun before.
    Taken,
    /// A read began after the session took it.
    Read,
}

impl Laid {
    /// Keeps `layout` for `input`; whether its command is to be sent now.
    pub(crate) fn ask(&mut self, input: &SourceRefOwned, layout: &TakeLayoutOwned) -> bool {
        let key = Key::of(input);
        let runs = self.0.get(&key).is_some_and(|asked| matches!(asked.at, Step::Sent | Step::Waits));
        let at = if runs { Step::Waits } else { Step::Sent };
        let (input, layout) = (input.clone(), layout.clone());
        self.0.insert(key, Asked { input, layout, at });
        !runs
    }

    /// The command for `key` ended; the layout to send next. One that failed is shown no longer.
    pub(crate) fn answered(&mut self, key: &Key, is_ok: bool) -> Option<(SourceRefOwned, TakeLayoutOwned)> {
        let asked = self.0.get_mut(key)?;
        if asked.at == Step::Waits {
            asked.at = Step::Sent;
            return Some((asked.input.clone(), asked.layout.clone()));
        }
        if is_ok {
            asked.at = Step::Taken;
        } else {
            self.0.remove(key);
        }
        None
    }

    /// Shows the layout of `key` no longer: its command was not sent.
    pub(crate) fn forget(&mut self, key: &Key) {
        self.0.remove(key);
    }

    /// Shows none of them any longer: a command ended without telling which.
    pub(crate) fn clear(&mut self) {
        self.0.clear();
    }

    /// A read of the session begins.
    pub(crate) fn read_begins(&mut self) {
        for asked in self.0.values_mut().filter(|asked| asked.at == Step::Taken) {
            asked.at = Step::Read;
        }
    }

    /// A read ended with `shown`: what it holds by now is forgotten, the rest laid over it.
    pub(crate) fn read_ended(&mut self, shown: &mut Shown) {
        self.0.retain(|_, asked| asked.at != Step::Read);
        self.lay_over(shown);
    }

    /// Puts the layouts asked for into `shown`.
    pub(crate) fn lay_over(&self, shown: &mut Shown) {
        for source in &mut shown.sources {
            let Some(asked) = self.0.get(&Key::of(&source.source)) else {
                continue;
            };
            if let Some(takes) = &mut source.takes {
                takes.layout = asked.layout.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_session_api::{TakeOnto, TakeSpread};
    use ww_api::prelude::MaxLen;

    fn input() -> SourceRefOwned {
        sw_record_testkit::source(sw_record_testkit::SOUND, "samples")
    }

    fn layout(spread: TakeSpread) -> TakeLayoutOwned {
        let off = MaxLen::new(Vec::new()).expect("no channel fits");
        TakeLayoutOwned { off, spread, onto: TakeOnto::Last }
    }

    #[test]
    fn a_second_layout_waits_for_the_first_and_only_the_newest_follows() {
        let (mut laid, key) = (Laid::default(), Key::of(&input()));
        assert!(laid.ask(&input(), &layout(TakeSpread::Apart)), "nothing is on its way");
        assert!(!laid.ask(&input(), &layout(TakeSpread::Apart)), "the first is on its way");
        assert!(!laid.ask(&input(), &layout(TakeSpread::Together)), "and still is");
        let next = laid.answered(&key, true).map(|(_, layout)| layout.spread);
        assert_eq!(next, Some(TakeSpread::Together), "the newest follows");
        assert!(laid.answered(&key, true).is_none(), "nothing is left to send");
    }

    #[test]
    fn a_read_that_began_before_the_answer_does_not_end_it() {
        let (mut laid, key) = (Laid::default(), Key::of(&input()));
        laid.ask(&input(), &layout(TakeSpread::Apart));
        laid.read_begins();
        laid.answered(&key, true);
        assert_eq!(laid.0.get(&key).map(|asked| asked.at), Some(Step::Taken), "that read may hold the old layout");
        laid.read_begins();
        assert_eq!(laid.0.get(&key).map(|asked| asked.at), Some(Step::Read));
    }

    #[test]
    fn a_layout_the_session_refused_is_shown_no_longer() {
        let (mut laid, key) = (Laid::default(), Key::of(&input()));
        laid.ask(&input(), &layout(TakeSpread::Apart));
        assert!(laid.answered(&key, false).is_none());
        assert!(laid.0.is_empty());
    }
}

//! The tracks, the format and the use the person asked for and the session's list does not hold yet. The panel shows them at
//! once, so the next click builds on the last one. Each has one command on its way at a time, so none overtakes another.

use crate::model::{Ask, Key, Shown};
use std::collections::BTreeMap;

/// What of an input a command sets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum What {
    Tracks,
    Format,
    Mode,
}

/// One thing of one input that is asked for: the newest ask takes the place of the one before.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Slot {
    input: Key,
    what: What,
}

impl Slot {
    /// What `ask` sets; `None` for one that is not shown before the session has it.
    pub(crate) fn of(ask: &Ask) -> Option<Self> {
        let (input, what) = match ask {
            Ask::LayOut(input, _) => (input, What::Tracks),
            Ask::SetFormat(input, _) => (input, What::Format),
            Ask::SetMode(input, _) => (input, What::Mode),
            _ => return None,
        };
        Some(Self { input: Key::of(input), what })
    }
}

/// What was asked for, by input.
#[derive(Debug, Default)]
pub(crate) struct Laid(BTreeMap<Slot, Asked>);

/// What an input was asked to have.
#[derive(Debug)]
struct Asked {
    ask: Ask,
    at: Step,
}

/// How far an ask came.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Its command is on its way.
    Sent,
    /// An older one's command is on its way; this one follows it.
    Waits,
    /// The session took it. A read that runs may have begun before.
    Taken,
    /// A read began after the session took it.
    Read,
}

impl Laid {
    /// Keeps `ask`; whether its command is to be sent now.
    pub(crate) fn ask(&mut self, ask: &Ask) -> bool {
        let Some(slot) = Slot::of(ask) else { return true };
        let runs = self.0.get(&slot).is_some_and(|asked| matches!(asked.at, Step::Sent | Step::Waits));
        let at = if runs { Step::Waits } else { Step::Sent };
        self.0.insert(slot, Asked { ask: ask.clone(), at });
        !runs
    }

    /// The command for `slot` ended; the one to send next. One that failed is shown no longer.
    pub(crate) fn answered(&mut self, slot: &Slot, is_ok: bool) -> Option<Ask> {
        let asked = self.0.get_mut(slot)?;
        if asked.at == Step::Waits {
            asked.at = Step::Sent;
            return Some(asked.ask.clone());
        }
        if is_ok {
            asked.at = Step::Taken;
        } else {
            self.0.remove(slot);
        }
        None
    }

    /// Shows what `slot` was asked to have no longer: its command was not sent.
    pub(crate) fn forget(&mut self, slot: &Slot) {
        self.0.remove(slot);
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

    /// Puts what was asked for into `shown`.
    pub(crate) fn lay_over(&self, shown: &mut Shown) {
        for (slot, asked) in &self.0 {
            match &asked.ask {
                Ask::LayOut(input, layout) => {
                    let source = shown.sources.iter_mut().find(|source| source.source == *input);
                    if let Some(takes) = source.and_then(|source| source.takes.as_mut()) {
                        takes.layout = layout.clone();
                    }
                }
                Ask::SetFormat(_, format) => {
                    if let Some(info) = shown.inputs.get_mut(&slot.input) {
                        info.format = Some(*format);
                    }
                }
                Ask::SetMode(_, mode) => {
                    if let Some(info) = shown.inputs.get_mut(&slot.input) {
                        info.mode = *mode;
                    }
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_api::sw_api_types::SourceRefOwned;
    use sw_api::sw_session_api::{InputBlock, InputFormat, InputRate, TakeLayoutOwned, TakeOnto, TakeSpread};
    use ww_api::prelude::MaxLen;

    fn input() -> SourceRefOwned {
        sw_record_testkit::source(sw_record_testkit::SOUND, "samples")
    }

    fn tracks(spread: TakeSpread) -> Ask {
        let off = MaxLen::new(Vec::new()).expect("no channel fits");
        Ask::LayOut(input(), TakeLayoutOwned { off, spread, onto: TakeOnto::Last })
    }

    fn format(rate: u64) -> Ask {
        let rate = InputRate::new(rate);
        Ask::SetFormat(input(), InputFormat { rate, bits: None, block: InputBlock::Default })
    }

    #[test]
    fn a_second_ask_waits_for_the_first_and_only_the_newest_follows() {
        let mut laid = Laid::default();
        let slot = Slot::of(&tracks(TakeSpread::Apart)).expect("tracks are shown at once");
        assert!(laid.ask(&tracks(TakeSpread::Apart)), "nothing is on its way");
        assert!(!laid.ask(&tracks(TakeSpread::Apart)), "the first is on its way");
        assert!(!laid.ask(&tracks(TakeSpread::Together)), "and still is");
        assert_eq!(laid.answered(&slot, true), Some(tracks(TakeSpread::Together)), "the newest follows");
        assert!(laid.answered(&slot, true).is_none(), "nothing is left to send");
    }

    #[test]
    fn the_format_does_not_wait_for_the_tracks_of_the_same_input() {
        let mut laid = Laid::default();
        assert!(laid.ask(&tracks(TakeSpread::Apart)));
        assert!(laid.ask(&format(48_000_000)), "it is another command");
        assert!(!laid.ask(&format(96_000_000)), "the first format is on its way");
        let slot = Slot::of(&format(0)).expect("a format is shown at once");
        assert_eq!(laid.answered(&slot, false), Some(format(96_000_000)), "the newest follows one that failed too");
    }

    #[test]
    fn a_read_that_began_before_the_answer_does_not_end_it() {
        let mut laid = Laid::default();
        let slot = Slot::of(&tracks(TakeSpread::Apart)).expect("tracks are shown at once");
        laid.ask(&tracks(TakeSpread::Apart));
        laid.read_begins();
        laid.answered(&slot, true);
        assert_eq!(laid.0.get(&slot).map(|asked| asked.at), Some(Step::Taken), "that read may hold the old layout");
        laid.read_begins();
        assert_eq!(laid.0.get(&slot).map(|asked| asked.at), Some(Step::Read));
    }

    #[test]
    fn an_ask_the_session_refused_is_shown_no_longer() {
        let mut laid = Laid::default();
        let slot = Slot::of(&tracks(TakeSpread::Apart)).expect("tracks are shown at once");
        laid.ask(&tracks(TakeSpread::Apart));
        assert!(laid.answered(&slot, false).is_none());
        assert!(laid.0.is_empty());
    }
}

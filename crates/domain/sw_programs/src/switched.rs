//! Which signed modules the person turned off, and of which they were told that they are in use (DATA-23).
//!
//! It is a file of its own beside the list of allowed programs, whose form older versions read. It changes in the same turn as
//! the list, and every look and every start reads it anew, so it holds in each Scopewright that runs. It names modules and not
//! files, so it holds for later versions too. A line it does not know voids all of it: then no signature allows a program.

use eventfull_module_api::is_id;
use std::collections::BTreeSet;

/// What stands between the word and the module's id in a line.
const BETWEEN: &str = "  ";
/// The word of a module that is turned off.
const OFF: &str = "off";
/// The word of one that is turned on, where [EVERY] is off.
const ON: &str = "on";
/// The word of one the person was told of.
const TOLD: &str = "told";
/// In place of an id after [OFF]: every module that is not turned on.
const EVERY: &str = "*";

/// Which way the person turns a signed module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    On,
    Off,
}

/// What the person said of signed modules.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Switched {
    off: BTreeSet<String>,
    on: BTreeSet<String>,
    told: BTreeSet<String>,
    /// Whether each module is off that is not in [Self::on]: what the person had turned off is lost, as others could change it.
    is_every_off: bool,
}

impl Switched {
    /// Every module off, until the person turns it on.
    pub(crate) fn every_off() -> Self {
        Self { is_every_off: true, ..Self::default() }
    }

    /// What [Self::to_text] wrote.
    ///
    /// # Errors
    ///
    /// Which line is not known, or that the last one is cut.
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        if !text.is_empty() && !text.ends_with('\n') {
            return Err("its last line is cut".to_owned());
        }
        let mut read = Self::default();
        for (at, line) in text.lines().enumerate() {
            let known = match line.split_once(BETWEEN) {
                Some((OFF, EVERY)) => {
                    read.is_every_off = true;
                    continue;
                }
                Some((OFF, id)) if is_id(id) => Some((&mut read.off, id)),
                Some((ON, id)) if is_id(id) => Some((&mut read.on, id)),
                Some((TOLD, id)) if is_id(id) => Some((&mut read.told, id)),
                _ => None,
            };
            let (modules, id) = known.ok_or_else(|| format!("line {} is not known", at + 1))?;
            modules.insert(id.to_owned());
        }
        Ok(read)
    }

    pub(crate) fn to_text(&self) -> String {
        let every = self.is_every_off.then(|| format!("{OFF}{BETWEEN}{EVERY}\n"));
        let lines = [(OFF, &self.off), (ON, &self.on), (TOLD, &self.told)];
        let lines = lines
            .into_iter()
            .flat_map(|(word, modules)| modules.iter().map(move |module| format!("{word}{BETWEEN}{module}\n")));
        every.into_iter().chain(lines).collect()
    }

    /// Whether the signatures of `module` allow nothing. Off counts more than on.
    pub(crate) fn is_off(&self, module: &str) -> bool {
        self.off.contains(module) || (self.is_every_off && !self.on.contains(module))
    }

    /// Turns `module` as the person said. They know of it then, so nobody tells them that it is in use.
    pub(crate) fn turn(&mut self, module: &str, turn: Turn) {
        self.off.remove(module);
        self.on.remove(module);
        match turn {
            Turn::Off => {
                self.off.insert(module.to_owned());
            }
            Turn::On if self.is_every_off => {
                self.on.insert(module.to_owned());
            }
            Turn::On => {}
        }
        self.told.insert(module.to_owned());
    }

    pub(crate) fn is_told(&self, module: &str) -> bool {
        self.told.contains(module)
    }

    /// Notes that the person is told of `module`; `false` where they were before.
    pub(crate) fn tell(&mut self, module: &str) -> bool {
        self.told.insert(module.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::{Switched, Turn};

    const MODULE: &str = "org.example.made";
    const OTHER: &str = "org.example.other";

    #[test]
    fn what_is_turned_off_stays_off_through_its_text() {
        let mut switched = Switched::default();
        assert_eq!(switched.to_text(), "");
        assert!(!switched.is_off(MODULE), "a signature counts until the person turns it off");
        switched.turn(MODULE, Turn::Off);
        assert!(switched.tell(OTHER) && !switched.tell(OTHER), "told once");
        let text = "off  org.example.made\ntold  org.example.made\ntold  org.example.other\n";
        assert_eq!(switched.to_text(), text);
        let mut read = Switched::parse(text).expect("its own text");
        assert_eq!(read, switched);
        assert!(read.is_off(MODULE) && !read.is_off(OTHER));
        read.turn(MODULE, Turn::On);
        assert!(!read.is_off(MODULE) && read.is_told(MODULE), "the person knows of it");
    }

    #[test]
    fn where_every_module_is_off_only_one_turned_on_counts() {
        let mut switched = Switched::every_off();
        assert!(switched.is_off(MODULE) && switched.is_off(OTHER));
        switched.turn(MODULE, Turn::On);
        let read = Switched::parse(&switched.to_text()).expect("its own text");
        assert!(!read.is_off(MODULE) && read.is_off(OTHER));
        switched.turn(MODULE, Turn::Off);
        assert!(switched.is_off(MODULE));
    }

    #[test]
    fn a_text_that_is_not_known_whole_is_refused() {
        for text in [
            "off  org.example.made",
            "off org.example.made\n",
            "of  org.example.made\n",
            "off  Made\n",
            "on  *\n",
            "\n",
        ] {
            assert!(Switched::parse(text).is_err(), "{text:?}");
        }
    }
}

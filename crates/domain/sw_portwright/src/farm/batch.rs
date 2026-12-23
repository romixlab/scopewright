//! What one button did to several dongles, told per dongle.

use super::Dongle;

/// What a button does to each dongle it reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Act {
    /// Switches plug VBUS off.
    Cut,
    /// Cuts plug VBUS for a moment.
    Cycle,
    /// Writes the latest firmware.
    Update,
}

/// A dongle a button acts on, named as it was when the button was pressed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    /// What the hub knows it by.
    pub key: String,
    /// The role it is reached under.
    pub role: String,
    /// Its serial number.
    pub serial: String,
}

impl Target {
    /// The target `dongle` is; `None` for one without a role, which nothing reaches.
    pub fn of(dongle: &Dongle) -> Option<Self> {
        Some(Self {
            key: dongle.key.clone(),
            role: dongle.role.clone()?,
            serial: dongle.serial.clone(),
        })
    }
}

/// What became of one dongle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    /// Its turn has not come.
    Waiting,
    /// It was asked and has not said that it did it.
    Asked,
    /// It said that it did it.
    Done,
    /// It did not do it, with the reason.
    Refused(String),
    /// It left, before it was asked or before it answered.
    Left,
    /// It was never asked: one before it failed.
    NotStarted,
}

impl Outcome {
    /// Whether nothing more comes.
    pub fn is_final(&self) -> bool {
        !matches!(self, Self::Waiting | Self::Asked)
    }
}

/// One press of a button that acts on several dongles. Its dongles are those it was made with.
#[derive(Debug, Clone)]
pub struct Batch {
    act: Act,
    targets: Vec<(Target, Outcome)>,
}

impl Batch {
    /// `act` on `targets`, none of them asked yet.
    pub fn new(act: Act, targets: Vec<Target>) -> Self {
        Self {
            act,
            targets: targets.into_iter().map(|target| (target, Outcome::Waiting)).collect(),
        }
    }

    /// What it does.
    pub fn act(&self) -> Act {
        self.act
    }

    /// Its dongles with what became of each.
    pub fn targets(&self) -> &[(Target, Outcome)] {
        &self.targets
    }

    /// Whether every dongle has its final outcome.
    pub fn is_over(&self) -> bool {
        self.targets.iter().all(|(_, outcome)| outcome.is_final())
    }

    /// The dongles to ask now, which count as asked from here on: every one for a power cycle, for the rest the next
    /// one once the last has its outcome.
    pub fn next(&mut self) -> Vec<Target> {
        let is_one_by_one = self.act != Act::Cycle;
        if is_one_by_one && self.targets.iter().any(|(_, outcome)| *outcome == Outcome::Asked) {
            return Vec::new();
        }
        let max = if is_one_by_one { 1 } else { self.targets.len() };
        let waiting = self.targets.iter_mut().filter(|(_, outcome)| *outcome == Outcome::Waiting).take(max);
        let asked = waiting.map(|(target, outcome)| {
            *outcome = Outcome::Asked;
            target.clone()
        });
        asked.collect()
    }

    /// The dongle of `key` came to `outcome`. A final outcome stays.
    pub fn settle(&mut self, key: &str, outcome: Outcome) {
        let target = self.targets.iter_mut().find(|(target, _)| target.key == key);
        if let Some((_, now)) = target.filter(|(_, now)| !now.is_final()) {
            *now = outcome;
        }
    }

    /// How many dongles came to an outcome that `is` is true for.
    pub fn count(&self, is: impl Fn(&Outcome) -> bool) -> usize {
        self.targets.iter().filter(|(_, outcome)| is(outcome)).count()
    }
}

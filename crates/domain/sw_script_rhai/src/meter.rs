//! Counts the steps of a script and ends it: at its limit, or when it is stopped.

use rhai::{Dynamic, Engine};
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use sw_script::host::STEPS_PER_LOOK;
use sw_script::{FaultKind, Go, Steps};

/// Nothing ended the script.
const NONE: u8 = 0;
/// It was stopped.
const STOPPED: u8 = 1;
/// It passed its steps.
const STEPS: u8 = 2;
/// Its variables hold too much.
const MEMORY: u8 = 3;
/// Its values are nested too deep.
const DEPTH: u8 = 4;
/// Its variables and what it made hold too much together.
const MADE: u8 = 5;

/// A limit of the values of a script.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Over {
    /// Their size.
    Memory,
    /// Their nesting.
    Depth,
    /// Their size together with that of the tracks it made.
    Made,
}

/// What is asked every [STEPS_PER_LOOK] steps whether the script goes on.
type Look = Box<dyn Fn(Steps) -> Go + Send + Sync>;

/// The steps of one engine.
///
/// One thread runs the script, so its counters need no order between them.
pub struct Meter {
    /// All steps: the machine's and those added.
    now: AtomicU64,
    /// The steps the machine counted.
    machine: AtomicU64,
    /// The steps of work done outside the machine.
    added: AtomicU64,
    /// The count at the last look.
    looked: AtomicU64,
    /// The count at the last command or wait, from which the limit counts.
    since: AtomicU64,
    ended: AtomicU8,
    steps_max: Steps,
    look: Look,
}

impl Meter {
    /// Bounds the scripts of `engine` to `steps_max` between two calls of [Self::restart], and asks `look` whether to
    /// go on.
    pub fn install(engine: &mut Engine, steps_max: Steps, look: Look) -> Arc<Self> {
        let meter = Arc::new(Self {
            now: AtomicU64::new(0),
            machine: AtomicU64::new(0),
            added: AtomicU64::new(0),
            looked: AtomicU64::new(0),
            since: AtomicU64::new(0),
            ended: AtomicU8::new(NONE),
            steps_max,
            look,
        });
        let counting = meter.clone();
        engine.on_progress(move |steps| counting.count(steps));
        meter
    }

    /// Notes that the machine is at `steps`; a value ends the script, and the script cannot catch it.
    fn count(&self, steps: u64) -> Option<Dynamic> {
        self.machine.store(steps, Ordering::Relaxed);
        let steps = steps.saturating_add(self.added.load(Ordering::Relaxed));
        self.now.store(steps, Ordering::Relaxed);
        let done = steps.saturating_sub(self.looked.load(Ordering::Relaxed));
        if done >= STEPS_PER_LOOK.get() {
            self.looked.store(steps, Ordering::Relaxed);
            if (self.look)(Steps::new(done)) == Go::End {
                self.stopped();
            }
        }
        if steps.saturating_sub(self.since.load(Ordering::Relaxed)) > self.steps_max.get() {
            self.ended.store(STEPS, Ordering::Relaxed);
        }
        (self.ended.load(Ordering::Relaxed) != NONE).then_some(Dynamic::UNIT)
    }

    /// Counts `steps` of work done outside the machine, before it is done; `false` when the script ends instead.
    #[must_use]
    pub fn spend(&self, steps: Steps) -> bool {
        let added = self.added.load(Ordering::Relaxed).saturating_add(steps.get());
        self.added.store(added, Ordering::Relaxed);
        self.count(self.machine.load(Ordering::Relaxed)).is_none()
    }

    /// Counts the limit anew: the script called a command or waited.
    pub fn restart(&self) {
        self.since.store(self.now.load(Ordering::Relaxed), Ordering::Relaxed);
    }

    /// Starts over for a machine that counts from zero.
    pub fn begin(&self) {
        for counter in [&self.now, &self.machine, &self.added, &self.looked, &self.since] {
            counter.store(0, Ordering::Relaxed);
        }
        self.ended.store(NONE, Ordering::Relaxed);
    }

    /// Lets what follows an end run: the `on_end`.
    pub fn go_on(&self) {
        self.restart();
        self.ended.store(NONE, Ordering::Relaxed);
    }

    /// Ends the script at its next step: it was stopped.
    pub fn stopped(&self) {
        self.ended.store(STOPPED, Ordering::Relaxed);
    }

    /// Notes that the script passed a limit of its values; the caller ends it.
    pub fn over(&self, limit: Over) {
        let code = match limit {
            Over::Memory => MEMORY,
            Over::Depth => DEPTH,
            Over::Made => MADE,
        };
        self.ended.store(code, Ordering::Relaxed);
    }

    /// What ended the script, in words.
    pub fn why(&self) -> &'static str {
        match self.ended.load(Ordering::Relaxed) {
            STOPPED => "stopped",
            MEMORY => "its variables hold too much together",
            DEPTH => "its values are nested too deep",
            MADE => "its variables and its tracks hold too much together",
            _ => "too many steps without a command or a wait",
        }
    }

    /// Whether the script used up its steps.
    pub fn is_out_of_steps(&self) -> bool {
        self.ended.load(Ordering::Relaxed) == STEPS
    }

    /// What ended the script, when the meter did.
    pub fn ended(&self) -> Option<FaultKind> {
        match self.ended.load(Ordering::Relaxed) {
            STOPPED => Some(FaultKind::Stopped),
            STEPS | MEMORY | DEPTH | MADE => Some(FaultKind::Limit),
            _ => None,
        }
    }
}

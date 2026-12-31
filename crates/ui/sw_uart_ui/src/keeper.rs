//! The settings this PC keeps of each port ([KeptPorts]), shared by the terminals of every window; read and written on
//! the session's pool for work that blocks.

use egui::Context;
use std::sync::Arc;
use sw_across::Across;
use sw_commands::Commands;
use sw_panels::{Api, Failed, Started};
use sw_uart::kept::{KeptPort, KeptPorts};

/// The one of all windows.
#[derive(Default)]
struct Held(Option<Arc<KeptPorts>>);

/// What a job on the file came to.
enum Did {
    Loaded(Result<(), String>),
    Saved(Result<(), String>),
}

/// A tile's hand on what is kept.
pub(crate) struct Keeper {
    api: Api,
    commands: Commands,
    kept: Arc<KeptPorts>,
    jobs: Started<Did>,
    is_loaded: bool,
    /// A write is on its way.
    is_saving: bool,
    /// Something changed since that write began.
    is_behind: bool,
    /// Why the file does not keep it.
    trouble: Option<String>,
}

impl Keeper {
    /// Reads what is kept, in the window of `ctx`.
    pub(crate) fn new(ctx: &Context, api: Api, commands: Commands) -> Self {
        let kept =
            Across::of(ctx).with(|Held(held)| Arc::clone(held.get_or_insert_with(|| Arc::new(KeptPorts::new(commands.terminals_file())))));
        let mut keeper = Self {
            api,
            commands,
            kept,
            jobs: Started::new(),
            is_loaded: false,
            is_saving: false,
            is_behind: false,
            trouble: None,
        };
        keeper.run("terminals.load", |kept| Did::Loaded(kept.load().map_err(|error| error.to_string())));
        keeper
    }

    /// Runs `job` on the pool for work that blocks. One that does not start counts as done: the settings hold in memory.
    fn run(&mut self, name: &'static str, job: fn(&KeptPorts) -> Did) {
        let (commands, kept) = (self.commands.clone(), Arc::clone(&self.kept));
        let started = self.jobs.start(|| {
            sw_panels::spawn(&self.api, name, |_caller| async move {
                commands.blocking(name, move || job(&kept)).await.map_err(Failed::from)
            })
        });
        if let Err(full) = started {
            self.ended(Some(full.to_string()));
        }
    }

    /// Takes in how the jobs on the file ended, and writes what changed since.
    pub(crate) fn poll(&mut self) {
        for done in self.jobs.poll() {
            match done {
                Ok(Did::Loaded(read)) => {
                    self.is_loaded = true;
                    self.trouble = read.err();
                }
                Ok(Did::Saved(written)) => self.ended(written.err()),
                Err(failure) => self.ended(Some(failure.to_string())),
            }
        }
    }

    /// A job is over, failed for the reason `trouble`.
    fn ended(&mut self, trouble: Option<String>) {
        (self.is_loaded, self.is_saving, self.trouble) = (true, false, trouble);
        if std::mem::take(&mut self.is_behind) {
            self.save();
        }
    }

    fn save(&mut self) {
        if self.is_saving {
            self.is_behind = true;
            return;
        }
        self.is_saving = true;
        self.run("terminals.save", |kept| Did::Saved(kept.save().map_err(|error| error.to_string())));
    }

    /// Whether what the file held is known; true too where it was not read.
    pub(crate) fn is_loaded(&self) -> bool {
        self.is_loaded
    }

    /// Whether a change is still on its way to the file: a tile that goes now would drop it.
    pub(crate) fn is_saving(&self) -> bool {
        self.is_saving
    }

    /// Why the settings hold until the app ends and no longer.
    pub(crate) fn trouble(&self) -> Option<&str> {
        self.trouble.as_deref()
    }

    /// What is kept of the port `name`; the defaults for one never opened.
    pub(crate) fn of(&self, name: &str) -> KeptPort {
        self.kept.of(name).unwrap_or_default()
    }

    /// The name of what was opened last.
    pub(crate) fn last(&self) -> Option<String> {
        self.kept.last()
    }

    /// Notes that the person opened `name`.
    pub(crate) fn opened(&mut self, name: &str) {
        self.kept.opened(name);
        self.save();
    }

    /// Changes what is kept of the port `name`.
    pub(crate) fn change(&mut self, name: &str, change: impl FnOnce(&mut KeptPort)) {
        self.kept.change(name, change);
        self.save();
    }
}

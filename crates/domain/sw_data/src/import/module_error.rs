//! What a module of readers did wrong, in words that name it (DATA-15).

use super::error::ImportError;
use super::wait::Ended;
use core::fmt;
use eventfull_table_api::{JobErrorOwned, name, sentence};
use eventfull_table_host::RunError;
use sw_modules::{ReaderModule, StartError};
use ww_si::{Bytes, Millis};

/// A module of readers that did not read a file.
///
/// Its texts come from the module: they are cut and cleaned, and shown as what the module says.
#[derive(Debug)]
pub struct ModuleError {
    /// The name of the module, or its id where there is none.
    pub module: String,
    /// What went wrong.
    pub fault: ModuleFault,
}

/// What went wrong with a module of readers.
#[derive(Debug)]
pub enum ModuleFault {
    /// It is not in use, or has no such reader.
    Missing,
    /// It did not start.
    Start(StartError),
    /// It refuses, or found a fault in the file.
    Refuses(JobErrorOwned),
    /// The app asked for what it does not take, such as a part that is not there.
    Asked(String),
    /// It answered against its contract, so it was ended.
    Broke(String),
    /// It gave more than an import takes, so it was ended.
    TooMuch {
        /// The most an import takes.
        max: Bytes<u64>,
    },
    /// It gave no answer for so long, so it was ended.
    Hangs {
        /// How long it was waited for.
        after: Millis<u32>,
    },
    /// It finds other parts in the file than when it was looked at, though the file is the same.
    OtherParts,
    /// The part is a grid, and only tables are taken in.
    Grid {
        /// The name of the part.
        part: String,
    },
    /// It answered, but got no further with the file for so long, so it was ended.
    Slow {
        /// The longest a look may get no further.
        max: Millis<u32>,
    },
    /// It ended, or failed without a reason of its own.
    Died(String),
}

impl fmt::Display for ModuleError {
    // spirit-level: allow(function-complexity) one sentence per variant, a split would scatter them
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the module \u{201c}{}\u{201d} ", self.module)?;
        match &self.fault {
            ModuleFault::Missing => f.write_str("is not in use, or does not have this reader"),
            ModuleFault::Start(error) => write!(f, "did not start: {}", sentence(&error.to_string())),
            ModuleFault::Refuses(error) => write!(f, "does not read the file: {error}"),
            ModuleFault::Asked(why) => write!(f, "cannot be asked for this: {why}"),
            ModuleFault::Broke(why) => write!(f, "is faulty and was ended: {why}"),
            ModuleFault::TooMuch { max } => write!(f, "gave more than {} bytes and was ended", max.get()),
            ModuleFault::Hangs { after } => {
                write!(f, "gave no answer for {:?} and was ended", core::time::Duration::from(*after))
            }
            ModuleFault::OtherParts => f.write_str("finds other parts in the file than when it was looked at: look at it again"),
            ModuleFault::Grid { part } => write!(f, "gives \u{201c}{part}\u{201d} as a grid, and only tables are taken in"),
            ModuleFault::Slow { max } => {
                let max = core::time::Duration::from(*max);
                write!(f, "got no further with the file for {max:?} and was ended")
            }
            ModuleFault::Died(why) => write!(f, "failed: {why}"),
        }
    }
}

impl core::error::Error for ModuleError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match &self.fault {
            ModuleFault::Start(error) => Some(&**error),
            ModuleFault::Refuses(error) => Some(error),
            _ => None,
        }
    }
}

/// The name of `module` as a sentence can show it.
pub(crate) fn name_of(module: &ReaderModule) -> String {
    let label = name(&module.label);
    if label.trim().is_empty() { name(&module.id) } else { label }
}

/// The error of `module` for `fault`.
pub(crate) fn module_error(module: &ReaderModule, fault: ModuleFault) -> ImportError {
    ImportError::Module(ModuleError { module: name_of(module), fault })
}

/// The error of a wait for `module` that ended.
pub(crate) fn ended(module: &ReaderModule, ended: Ended) -> ImportError {
    match ended {
        Ended::Stopped => ImportError::Cancelled,
        Ended::Silent(after) => module_error(module, ModuleFault::Hangs { after }),
    }
}

/// The error of a run of `module`: the app's own as it was, any other with the name of the module.
pub(crate) fn run_error(module: &ReaderModule, error: RunError) -> ImportError {
    let fault = match error {
        RunError::Stopped => return ImportError::Cancelled,
        RunError::Source(error) | RunError::Sink(error) => match error.downcast::<ImportError>() {
            Ok(own) => return *own,
            Err(error) => return ImportError::Source(std::io::Error::other(error)),
        },
        RunError::Module(error) => ModuleFault::Refuses(error.with_sentences()),
        RunError::Request(how) => ModuleFault::Asked(how),
        RunError::Answer(how) => ModuleFault::Broke(sentence(&how)),
        RunError::TooMuch { max } => ModuleFault::TooMuch { max: Bytes::new(max) },
        RunError::Call(error) => {
            let why = error.to_string();
            match error.into_cause().map(|cause| cause.downcast::<ImportError>()) {
                Some(Ok(of_its_process)) => return module_error(module, of_process(*of_its_process)),
                _ => ModuleFault::Died(sentence(&why)),
            }
        }
        other => ModuleFault::Died(sentence(&other.to_string())),
    };
    module_error(module, fault)
}

/// The error of `module` for `error`, that of its process. One that did not start at all is no fault of the module.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn process_error(module: &ReaderModule, error: ImportError) -> ImportError {
    match error {
        ImportError::Start(error) => ImportError::Start(error),
        error => module_error(module, of_process(error)),
    }
}

/// What the end of the process of a module means for the module.
fn of_process(error: ImportError) -> ModuleFault {
    match error {
        ImportError::Hangs { after } => ModuleFault::Hangs { after },
        ImportError::Nonsense(why) => ModuleFault::Broke(sentence(&why)),
        ImportError::Gone { why } => ModuleFault::Died(sentence(&why)),
        ImportError::Start(error) => ModuleFault::Start(error.into()),
        other => ModuleFault::Died(sentence(&other.to_string())),
    }
}

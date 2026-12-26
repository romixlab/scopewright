//! What an import that failed is told as. The commands answer anyone, also an agent, so their words are the app's alone: what
//! an [ImportError] quotes may come from the file.

use eventfull_dataset::DatasetError;
use eventfull_table_api::JobErrorOwned;
use sw_data::import::{ImportError, ModuleError, ModuleFault, SinkError};
use sw_data_api::{DataError, DiskError};

/// A setting that a reader refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RefusedSetting<'a> {
    /// The id of its group.
    pub group: &'a str,
    /// The name of the field.
    pub field: &'a str,
    /// Why, in a sentence of the reader.
    pub reason: &'a str,
}

/// The setting that `error` is about, where it is a reader's refusal of one.
#[must_use]
pub fn refused_setting(error: &ImportError) -> Option<RefusedSetting<'_>> {
    match error {
        ImportError::Module(ModuleError {
            fault: ModuleFault::Refuses(JobErrorOwned::Setting { group, field, reason }),
            ..
        }) => Some(RefusedSetting { group, field, reason }),
        _ => None,
    }
}

/// Why the job of an import failed, without a word of the file.
#[must_use]
pub fn job_error(error: &ImportError) -> String {
    let fixed = match error {
        ImportError::Csv(_) | ImportError::Columns(_) => {
            "the text does not read as a table so: `data.preview_import` shows what the choices make of it"
        }
        ImportError::Module(_) => "the reader did not take the file in: the import window says why",
        ImportError::Nonsense(_) | ImportError::Refused(_) => "the program that reads the file is faulty or of another version",
        ImportError::Sink(SinkError::Refused(DatasetError::Store(_))) => {
            "the project does not store the table: its disk is full or fails, or the project was closed or is only read"
        }
        ImportError::Sink(SinkError::Refused(_)) => "the project does not take the table: its path is in use, or a name in it is refused",
        ImportError::Start(_)
        | ImportError::Gone { .. }
        | ImportError::Hangs { .. }
        | ImportError::Source(_)
        | ImportError::Changed(_)
        | ImportError::Sink(_)
        | ImportError::Cancelled => return error.to_string(),
    };
    fixed.to_owned()
}

/// `error` as a command on data answers it.
///
/// # Errors
///
/// A sentence, where it is the program that reads the file and not the file.
pub fn data_error(error: &ImportError) -> Result<DataError, String> {
    let why = match error {
        ImportError::Csv(_) | ImportError::Columns(_) => DiskError::NoTable,
        ImportError::Source(_) | ImportError::Changed(_) => DiskError::Io,
        _ => return Err(job_error(error)),
    };
    Ok(DataError::Disk { why })
}

//! The reader of LabSpec files (DATA-13).

// It goes once the reader is written.
use sw_import_labspec as _;

use eventfull_reader_module::Module;

/// `module` with this reader and its settings.
pub(crate) const fn add(module: Module) -> Module {
    module
}

//! The reader of CSV and pasted tables (DATA-15).

// It goes once the reader is written.
use sw_import_csv as _;

use eventfull_reader_module::Module;

/// `module` with this reader and its settings.
pub(crate) const fn add(module: Module) -> Module {
    module
}

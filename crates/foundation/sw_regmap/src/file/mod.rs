//! Register maps as TOML files: `files/regmaps/<name>.toml` in a project, or the same file kept on this PC. Only the
//! limit of such a file stands here yet (I2C-5).

use serde as _;
use toml as _;

/// Most bytes of a map file: 1 MiB.
pub const FILE_MAX: usize = 1 << 20;

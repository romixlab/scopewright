//! The name of an I2C bus: a device's role and the bus's path in its API, fit for the name of a file.

use core::fmt;

/// Longest role, in bytes.
pub const ROLE_MAX: usize = 32;
/// Longest bus path, in bytes.
pub const PATH_MAX: usize = 128;

/// An I2C bus something is kept for: a device's role and the bus's path in its API.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Bus {
    role: String,
    path: String,
}

/// The role or path names no bus anything can be kept for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadBus;

impl fmt::Display for BadBus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("no I2C bus a file can be kept for")
    }
}

impl core::error::Error for BadBus {}

impl Bus {
    /// The bus at `path` ("i2c\[0\]") of the device of `role` ("pw0").
    ///
    /// # Errors
    ///
    /// [BadBus] for a role with anything but letters, digits, `-` and `_`, or a path with anything but those, `.`,
    /// `[` and `]`, or for either empty or too long.
    pub fn new(role: &str, path: &str) -> Result<Self, BadBus> {
        let plain = |c: char| c.is_ascii_alphanumeric() || c == '-' || c == '_';
        let role_ok = (1..=ROLE_MAX).contains(&role.len()) && role.chars().all(plain);
        let path_ok = (1..=PATH_MAX).contains(&path.len())
            && path.chars().all(|c| plain(c) || matches!(c, '.' | '[' | ']'))
            && !path.starts_with('.');
        if !role_ok || !path_ok {
            return Err(BadBus);
        }
        Ok(Self { role: role.to_owned(), path: path.to_owned() })
    }

    /// The device's role.
    pub fn role(&self) -> &str {
        &self.role
    }

    /// The bus's path in the device's API.
    pub fn path(&self) -> &str {
        &self.path
    }
}

#[cfg(test)]
mod tests {
    use super::{BadBus, Bus};

    #[test]
    fn a_bus_is_a_plain_role_and_path() {
        assert!(Bus::new("pw0", "sensors.i2c[1]").is_ok());
        for (role, path) in [("", "i2c[0]"), ("pw/0", "i2c[0]"), ("pw0", "../x"), ("pw0", ".i2c"), ("pw0", "")] {
            assert_eq!(Bus::new(role, path), Err(BadBus), "{role} {path}");
        }
    }
}

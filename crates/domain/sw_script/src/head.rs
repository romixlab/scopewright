//! The first line of a script: `// scopewright 45, reads uart`. It names the API version the script was written for
//! and, for a decoder, the items it reads.

/// What a decoder script reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Reads {
    /// The bytes a UART received, in chunks.
    #[default]
    Uart,
    /// The transactions of an I2C bus.
    I2c,
}

/// What the first line says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Head {
    /// The version of the command API the script was written for; `None` when the line names none.
    // spirit-level: allow(exact-units-plain-number) a version number, as sw_api::VERSION
    pub version: Option<u32>,
    /// What a decoder reads.
    pub reads: Reads,
}

/// The head of the script `text`; what the line does not say is as by default.
#[must_use]
pub fn head(text: &str) -> Head {
    let line = text.lines().next().unwrap_or_default().trim();
    let Some(rest) = line.strip_prefix("//").map(str::trim_start).and_then(|line| line.strip_prefix("scopewright ")) else {
        return Head::default();
    };
    let mut parts = rest.split(',').map(str::trim);
    let version = parts.next().and_then(|version| version.parse().ok());
    let reads = match parts.next().and_then(|part| part.strip_prefix("reads ")).map(str::trim) {
        Some("i2c") => Reads::I2c,
        _ => Reads::Uart,
    };
    Head { version, reads }
}

/// The first line of a script written now.
#[must_use]
pub fn first_line() -> String {
    format!("// scopewright {}", sw_api::VERSION)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_line_names_the_version_and_the_input() {
        let version = Some(sw_api::VERSION);
        assert_eq!(head(&first_line()), Head { version, reads: Reads::Uart });
        assert_eq!(head("// scopewright 7, reads i2c\nlet a = 1;"), Head { version: Some(7), reads: Reads::I2c });
    }

    #[test]
    fn a_text_without_it_has_no_version() {
        for text in ["", "let a = 1;", "// scopewright", "// scopewright x", "// another 45"] {
            assert_eq!(head(text).version, None, "{text:?}");
        }
    }
}

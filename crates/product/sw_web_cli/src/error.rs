//! Why the folder could not be made or served.

use std::fmt;
use std::path::PathBuf;
use std::process::ExitStatus;
use ww_si::Bytes;

/// Why the folder of the web build could not be made or served.
#[derive(Debug)]
pub enum Error {
    /// A file or folder could not be read or written.
    File(PathBuf, std::io::Error),
    /// cargo did not run.
    Cargo(std::io::Error),
    /// cargo ran and failed; its own lines say why.
    Build(ExitStatus),
    /// wasm-bindgen refused the WebAssembly.
    Bindgen(Box<dyn std::error::Error + Send + Sync>),
    /// Cargo.lock is no lock file.
    Lock(toml::de::Error),
    /// The manifest is no JSON.
    Manifest(serde_json::Error),
    /// The app is larger than [crate::BROTLI_MAX] once compressed.
    TooLarge {
        /// Its size, compressed with brotli.
        size: Bytes<u64>,
    },
    /// An address that means every network of this PC.
    EveryNetwork,
    /// The address could not be listened on.
    Listen(std::net::SocketAddr, std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::File(path, error) => write!(f, "{}: {error}", path.display()),
            Self::Cargo(error) => write!(f, "cargo did not start: {error}"),
            Self::Build(status) => write!(f, "cargo could not build the app ({status})"),
            Self::Bindgen(error) => write!(f, "wasm-bindgen refused the WebAssembly: {error}"),
            Self::Lock(error) => write!(f, "Cargo.lock is no lock file: {error}"),
            Self::Manifest(error) => write!(f, "the manifest is no JSON: {error}"),
            Self::TooLarge { size } => write!(
                f,
                "the app is {} bytes compressed with brotli, over the limit of {}: find what grew, or raise BROTLI_MAX",
                size.get(),
                crate::BROTLI_MAX.get()
            ),
            Self::EveryNetwork => f.write_str("name one address of this PC: 0.0.0.0 would serve every network it is on"),
            Self::Listen(address, error) => write!(f, "cannot listen on {address}: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::File(_, error) | Self::Cargo(error) | Self::Listen(_, error) => Some(error),
            Self::Bindgen(error) => Some(&**error),
            Self::Lock(error) => Some(error),
            Self::Manifest(error) => Some(error),
            Self::Build(_) | Self::TooLarge { .. } | Self::EveryNetwork => None,
        }
    }
}

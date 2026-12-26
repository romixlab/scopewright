//! What is taken in, read at an offset: a file of this PC, or bytes in memory.

use std::io::{self, Read};
use std::sync::Arc;
use sw_data::import::FileBytes;
use ww_si::Bytes;

/// A file opened once for an import.
///
/// A clone is the same open file: a look and the import after it read what was opened, also where another file takes its
/// name meanwhile. Reads are at an offset, so clones do not disturb each other.
#[derive(Debug, Clone)]
pub struct SourceFile {
    held: Held,
    name: Arc<str>,
    size: Bytes<u64>,
    mark: Arc<str>,
}

#[derive(Debug, Clone)]
enum Held {
    #[cfg(not(target_arch = "wasm32"))]
    Disk(Arc<std::fs::File>),
    Memory(Arc<[u8]>),
}

/// The size of the memory `bytes`.
fn length(bytes: &[u8]) -> Bytes<u64> {
    Bytes::new(bytes.len() as u64)
}

impl SourceFile {
    /// The bytes `bytes` of a file called `name`: one picked in a browser, or a pasted text.
    #[must_use]
    pub fn held(name: &str, bytes: Arc<[u8]>) -> Self {
        Self {
            size: length(&bytes),
            held: Held::Memory(bytes),
            name: name.into(),
            // nothing can change them
            mark: "".into(),
        }
    }

    /// Opens the file at `path`. A folder, a pipe and a device are refused: a read of those may never end.
    ///
    /// # Errors
    ///
    /// It is no plain file, or it cannot be opened.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn open(path: &std::path::Path) -> io::Result<Self> {
        let plain = |meta: &std::fs::Metadata| {
            let no = || io::Error::new(io::ErrorKind::InvalidInput, "it is not a plain file");
            meta.is_file().then_some(()).ok_or_else(no)
        };
        // before it is opened, as opening a pipe waits for its writer
        plain(&std::fs::metadata(path)?)?;
        let file = std::fs::File::open(path)?;
        let meta = file.metadata()?;
        plain(&meta)?;
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        Ok(Self {
            size: Bytes::new(meta.len()),
            mark: disk::mark(&meta)?.into(),
            held: Held::Disk(Arc::new(file)),
            name: name.into(),
        })
    }

    /// At most `most` bytes from its first on.
    ///
    /// # Errors
    ///
    /// They cannot be read.
    pub fn head(&self, most: Bytes<u32>) -> io::Result<Vec<u8>> {
        let len = u32::try_from(self.size.get()).unwrap_or(u32::MAX).min(most.get());
        self.read_at(Bytes::new(0), Bytes::new(len))
    }

    /// It from its first byte on, for a reader that goes through it once.
    pub(crate) fn reader(&self) -> Through {
        Through { file: self.clone(), at: Bytes::new(0) }
    }

    /// The `len` bytes at `at`; fewer where it ends before.
    fn read_at(&self, at: Bytes<u64>, len: Bytes<u32>) -> io::Result<Vec<u8>> {
        match &self.held {
            #[cfg(not(target_arch = "wasm32"))]
            Held::Disk(file) => disk::read_at(file, at, len),
            Held::Memory(bytes) => {
                let from = usize::try_from(at.get()).unwrap_or(usize::MAX).min(bytes.len());
                let len = usize::try_from(len.get()).unwrap_or(usize::MAX);
                let to = from.saturating_add(len).min(bytes.len());
                Ok(bytes.get(from..to).unwrap_or_default().to_vec())
            }
        }
    }

    fn check(&self) -> io::Result<()> {
        match &self.held {
            #[cfg(not(target_arch = "wasm32"))]
            Held::Disk(file) => {
                let meta = file.metadata()?;
                if Bytes::new(meta.len()) == self.size && disk::mark(&meta)? == *self.mark {
                    Ok(())
                } else {
                    Err(io::Error::other("it changed while it was read"))
                }
            }
            Held::Memory(_) => Ok(()),
        }
    }
}

impl FileBytes for SourceFile {
    fn name(&self) -> &str {
        &self.name
    }

    fn size(&self) -> Bytes<u64> {
        self.size
    }

    fn mark(&self) -> String {
        (*self.mark).to_owned()
    }

    fn bytes(&mut self, at: Bytes<u64>, len: Bytes<u32>) -> io::Result<Vec<u8>> {
        self.check()?;
        self.read_at(at, len)
    }

    fn unchanged(&mut self) -> io::Result<()> {
        self.check()
    }
}

/// A [SourceFile] read from its first byte on. Its end is told only where the file is still what was opened.
#[derive(Debug)]
pub(crate) struct Through {
    file: SourceFile,
    at: Bytes<u64>,
}

impl Read for Through {
    fn read(&mut self, to: &mut [u8]) -> io::Result<usize> {
        if to.is_empty() {
            return Ok(0);
        }
        let most = u32::try_from(to.len()).unwrap_or(u32::MAX);
        let came = self.file.read_at(self.at, Bytes::new(most))?;
        if came.is_empty() {
            self.file.check()?;
        }
        // never more than was asked for
        for (to, byte) in to.iter_mut().zip(&came) {
            *to = *byte;
        }
        self.at = self.at.saturating_add(length(&came));
        Ok(came.len())
    }
}

/// Files of a disk.
#[cfg(not(target_arch = "wasm32"))]
mod disk {
    use std::fs::{File, Metadata};
    use std::io;
    use std::time::UNIX_EPOCH;
    use ww_si::Bytes;

    /// What tells one version of a file from another beside its size: when it was written last, and which file it is.
    pub(super) fn mark(meta: &Metadata) -> io::Result<String> {
        // a time before 1970 counts from there backwards
        let written = match meta.modified()?.duration_since(UNIX_EPOCH) {
            Ok(after) => format!("{}", after.as_nanos()),
            Err(before) => format!("-{}", before.duration().as_nanos()),
        };
        Ok(format!("{written} {}", which(meta)))
    }

    #[cfg(unix)]
    fn which(meta: &Metadata) -> String {
        use std::os::unix::fs::MetadataExt;
        format!("{} {}", meta.dev(), meta.ino())
    }

    #[cfg(windows)]
    fn which(meta: &Metadata) -> String {
        use std::os::windows::fs::MetadataExt;
        format!("{}", meta.creation_time())
    }

    /// The `len` bytes of `file` at `at`; fewer where it ends before.
    pub(super) fn read_at(file: &File, at: Bytes<u64>, len: Bytes<u32>) -> io::Result<Vec<u8>> {
        let len = usize::try_from(len.get()).map_err(io::Error::other)?;
        let mut bytes = vec![0; len];
        let mut had = 0_usize;
        while let Some(rest) = bytes.get_mut(had..).filter(|rest| !rest.is_empty()) {
            let from = at.saturating_add(Bytes::new(had as u64));
            match some_at(file, rest, from.get()) {
                Ok(0) => break,
                Ok(came) => had = had.saturating_add(came),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        bytes.truncate(had);
        Ok(bytes)
    }

    #[cfg(unix)]
    fn some_at(file: &File, to: &mut [u8], at: u64) -> io::Result<usize> {
        std::os::unix::fs::FileExt::read_at(file, to, at)
    }

    #[cfg(windows)]
    fn some_at(file: &File, to: &mut [u8], at: u64) -> io::Result<usize> {
        std::os::windows::fs::FileExt::seek_read(file, to, at)
    }
}

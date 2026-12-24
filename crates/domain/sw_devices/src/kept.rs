//! How each source's next recording is laid out on tracks (TL-296): the person's choice, by the key of the source's
//! device, held in memory and, natively, kept in a file over a restart.

use crate::locked;
use std::collections::BTreeMap;
use std::sync::Mutex;
use sw_api::sw_session_api::TakeLayoutOwned;

/// Most sources whose layout is held.
pub const TAKE_LAYOUTS_MAX: u32 = 256;

/// Why a layout is not held, or held in memory alone.
#[derive(Debug)]
pub enum TakeLayoutsError {
    /// As many sources have a layout as are held.
    TooMany,
    /// The file could not be read or written.
    Io(std::io::Error),
    /// The file holds no layouts this version reads.
    #[cfg(not(target_arch = "wasm32"))]
    NotLayouts(String),
}

impl core::fmt::Display for TakeLayoutsError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::TooMany => write!(f, "at most {TAKE_LAYOUTS_MAX} sources keep how they are recorded"),
            Self::Io(e) => write!(f, "the sources' settings could not be read or written: {e}"),
            #[cfg(not(target_arch = "wasm32"))]
            Self::NotLayouts(why) => write!(f, "the file of the sources' settings does not read: {why}"),
        }
    }
}

impl core::error::Error for TakeLayoutsError {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            _ => None,
        }
    }
}

/// The layout of each source a client set one for, by its device's key.
type Layouts = BTreeMap<String, TakeLayoutOwned>;

/// How each source's next recording is laid out, by its device's key.
#[derive(Debug, Default)]
pub struct TakeLayouts {
    layouts: Mutex<Layouts>,
    #[cfg(not(target_arch = "wasm32"))]
    file: Mutex<Option<std::path::PathBuf>>,
}

impl TakeLayouts {
    /// The layout of the source of the device `key`: the default until one is set.
    pub fn of(&self, key: &str) -> TakeLayoutOwned {
        locked(&self.layouts).get(key).cloned().unwrap_or_default()
    }

    /// Lays out the next recordings of the device `key` as `layout`.
    ///
    /// # Errors
    ///
    /// [TakeLayoutsError::TooMany] past [TAKE_LAYOUTS_MAX] sources, nothing changed; any other when the file does not
    /// keep it: the layout then holds until the process ends.
    pub fn set(&self, key: &str, layout: TakeLayoutOwned) -> Result<(), TakeLayoutsError> {
        {
            let mut layouts = locked(&self.layouts);
            insert(&mut layouts, key, layout.clone())?;
        }
        #[cfg(not(target_arch = "wasm32"))]
        if let Some(file) = &*locked(&self.file) {
            // read again: another process of the app may have kept another source's since
            let mut kept = file::read(file)?;
            insert(&mut kept, key, layout)?;
            file::write(file, &kept)?;
        }
        Ok(())
    }

    /// Keeps the layouts in `file` from now on, and takes those it holds.
    ///
    /// # Errors
    ///
    /// Why the file does not read; the layouts are then the defaults, and the file stays as it is.
    #[cfg(not(target_arch = "wasm32"))]
    pub fn keep_in(&self, file: std::path::PathBuf) -> Result<(), TakeLayoutsError> {
        let read = file::read(&file);
        *locked(&self.file) = Some(file);
        *locked(&self.layouts) = read?;
        Ok(())
    }
}

/// Puts `layout` under `key`, within [TAKE_LAYOUTS_MAX].
fn insert(layouts: &mut Layouts, key: &str, layout: TakeLayoutOwned) -> Result<(), TakeLayoutsError> {
    let full = usize::try_from(TAKE_LAYOUTS_MAX).is_ok_and(|max| layouts.len() >= max);
    if full && !layouts.contains_key(key) {
        return Err(TakeLayoutsError::TooMany);
    }
    layouts.insert(key.to_owned(), layout);
    Ok(())
}

/// The file of the layouts, as JSON.
#[cfg(not(target_arch = "wasm32"))]
mod file {
    use super::{Layouts, TAKE_LAYOUTS_MAX, TakeLayoutsError as Error};
    use serde::{Deserialize, Serialize};
    use std::collections::BTreeMap;
    use std::io::{ErrorKind, Read as _, Write as _};
    use std::path::Path;
    use sw_api::sw_session_api::{TakeLayoutOwned, TakeOnto, TakeSpread};
    use wire_weaver::shrink_wrap::MaxLen;
    use ww_si::Bytes;
    use ww_si::exact_units::Index;

    /// What the file says it is.
    const FORMAT: &str = "scopewright-sources";
    /// The version of the file's form.
    const FORMAT_VERSION: u32 = 1;
    /// Longest file read.
    const FILE_MAX: Bytes<u64> = Bytes::new(4 << 20);

    /// The file as JSON.
    #[derive(Serialize, Deserialize)]
    struct File {
        format: String,
        version: u32,
        /// What is kept of each source, by its device's key.
        sources: BTreeMap<String, Kept>,
    }

    /// What is kept of a source.
    #[derive(Serialize, Deserialize)]
    struct Kept {
        /// A track for each channel, not one for all.
        #[serde(default)]
        track_each: bool,
        /// Each recording on tracks of its own, not the last one's.
        #[serde(default)]
        new_tracks: bool,
        /// The channels left out, counted from 0.
        #[serde(default)]
        channels_off: Vec<u16>,
    }

    impl Kept {
        fn of(layout: &TakeLayoutOwned) -> Self {
            Self {
                track_each: layout.spread == TakeSpread::Apart,
                new_tracks: layout.onto == TakeOnto::New,
                channels_off: layout.off.iter().map(|channel| channel.get()).collect(),
            }
        }

        fn layout(&self) -> Result<TakeLayoutOwned, Error> {
            let off = self.channels_off.iter().copied().map(Index::new).collect();
            Ok(TakeLayoutOwned {
                spread: if self.track_each { TakeSpread::Apart } else { TakeSpread::Together },
                onto: if self.new_tracks { TakeOnto::New } else { TakeOnto::Last },
                off: MaxLen::new(off).map_err(|e| Error::NotLayouts(format!("too many channels off: {e:?}")))?,
            })
        }
    }

    /// The layouts `file` holds; none while there is no file.
    pub(super) fn read(file: &Path) -> Result<Layouts, Error> {
        let opened = match std::fs::File::open(file) {
            Ok(opened) => opened,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Layouts::new()),
            Err(e) => return Err(Error::Io(e)),
        };
        let mut text = Vec::new();
        opened.take(FILE_MAX.get()).read_to_end(&mut text).map_err(Error::Io)?;
        if text.len() as u64 >= FILE_MAX.get() {
            return Err(Error::NotLayouts(format!("{} bytes or longer", FILE_MAX.get())));
        }
        let file: File = serde_json::from_slice(&text).map_err(|e| Error::NotLayouts(e.to_string()))?;
        if file.format != FORMAT || file.version != FORMAT_VERSION {
            return Err(Error::NotLayouts(format!("{} version {}", file.format, file.version)));
        }
        if usize::try_from(TAKE_LAYOUTS_MAX).is_ok_and(|max| file.sources.len() > max) {
            return Err(Error::TooMany);
        }
        file.sources.into_iter().map(|(key, kept)| Ok((key, kept.layout()?))).collect()
    }

    /// Writes `layouts` to `file` in one step, over what it held.
    pub(super) fn write(file: &Path, layouts: &Layouts) -> Result<(), Error> {
        let sources = layouts.iter().map(|(key, layout)| (key.clone(), Kept::of(layout))).collect();
        let whole = File { format: FORMAT.to_owned(), version: FORMAT_VERSION, sources };
        let mut text = serde_json::to_vec_pretty(&whole).map_err(|e| Error::NotLayouts(e.to_string()))?;
        text.push(b'\n');
        let folder = file.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(folder).map_err(Error::Io)?;
        let mut aside = tempfile::Builder::new().prefix(".").tempfile_in(folder).map_err(Error::Io)?;
        aside.write_all(&text).map_err(Error::Io)?;
        aside.as_file().sync_all().map_err(Error::Io)?;
        aside.persist(file).map_err(|e| Error::Io(e.error))?;
        Ok(())
    }
}

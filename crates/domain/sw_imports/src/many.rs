//! Many files the person gave at once: opened, looked at and taken in one after the other (DATA-15).
//!
//! No file is held open between two steps, as a system lets a program open only so many. So a file is opened again for each,
//! and what is taken in is still only the version that was looked at.

#[cfg(not(target_arch = "wasm32"))]
use crate::folder::{Walk, name_of};
use crate::host::NotBegun;
use crate::job::{Go, begin};
use crate::listing::{Batch, Later, Read};
use crate::picked::{From, Imports, Picked, TakeIn};
#[cfg(not(target_arch = "wasm32"))]
use crate::picked::{
    can_log_reader, fst_reader, ghw_reader, mcap_reader, packets_reader, raw_sound_reader, saleae_reader, sigrok_reader, sound_reader,
    vcd_reader,
};
use crate::running::{NOTHING, Running, Told, away};
use crate::several::{Several, Shared};
use core::cell::RefCell;
use core::ops::ControlFlow;
#[cfg(not(target_arch = "wasm32"))]
use eventfull_reader_api::Sure;
use eventfull_store::Store;
use std::sync::Arc;
use sw_data::disk::Weighs;
#[cfg(not(target_arch = "wasm32"))]
use sw_data::import::ReaderOffer;
use sw_data::import::{FileBytes, ImportError, Looked, Offered, Progress, ReadAs};
use ww_si::units::Item;
use ww_si::{Bytes, Count, Index};

/// The most files of one import. More are named and left out.
pub const FILES_MAX: Count<Item, u32> = Count::new(1000);

/// One of many files.
#[derive(Debug, Clone)]
pub struct ManyFile {
    /// Its name.
    pub name: String,
    /// Its size when it was opened first.
    pub size: Bytes<u64>,
    /// Who may read it, or why it was not opened.
    pub offered: Result<Offered, String>,
    from: From,
}

/// What of the picked files and folders is not among the files, each by its name.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// Files of a folder that no reader knows.
    pub unknown: Vec<String>,
    /// What lies in a folder and is no plain file: the folders below it.
    pub others: Vec<String>,
    /// Files past [FILES_MAX].
    pub over: Vec<String>,
    /// Folders with more entries than are looked at, 10,000 for all folders of one import: nobody looked at the rest.
    pub cut: Vec<String>,
}

/// Many files the person gave, with who may read each. A clone is the same files.
#[derive(Clone)]
pub struct Many {
    imports: Imports,
    files: Arc<[ManyFile]>,
    left: LeftOut,
    /// The project they were picked for.
    project: Arc<Store>,
}

/// How far all files are, seen from one of them.
struct Along<'a> {
    go: Go<'a>,
    /// The bytes of the files before it.
    before: Bytes<u64>,
    /// The bytes of all.
    of: Bytes<u64>,
}

impl Along<'_> {
    fn go(&self, now: Progress) -> ControlFlow<()> {
        (self.go)(Progress {
            read: self.before.saturating_add(now.read),
            of: self.of,
            rows: now.rows,
        })
    }
}

/// What the person gave as one thing, once it is open.
pub enum Given {
    /// A file.
    File(Box<Picked>),
    /// A folder, by the files in it that a reader knows.
    Folder(Many),
}

impl Imports {
    /// Opens one thing the person gave, and asks who may read it: a file as [Self::pick] does, a folder as
    /// [Self::pick_many]. Which of the two it is is found on the thread, as a disk far away may answer late.
    pub fn pick_any(&self, given: From) -> Running<Given> {
        let imports = self.clone();
        away(&self.host, self.person, move |go| {
            #[cfg(not(target_arch = "wasm32"))]
            if matches!(&given, From::Disk(path) if path.is_dir()) {
                return Ok(Given::Folder(imports.many(vec![given], go)?));
            }
            Ok(Given::File(Box::new(imports.open_now((given, Self::offers), go)?)))
        })
    }

    /// Opens the files the person picked and asks who may read each. A folder gives the files right in it that a reader knows.
    /// One that cannot be opened is in the list with the reason. No program with the network is given a byte of them.
    pub fn pick_many(&self, picked: Vec<From>) -> Running<Many> {
        let imports = self.clone();
        away(&self.host, self.person, move |go| imports.many(picked, go))
    }

    fn many(&self, picked: Vec<From>, go: Go<'_>) -> Result<Many, ImportError> {
        let mut gathered = Gathered { files: Vec::new(), left: LeftOut::default() };
        gathered.all(self, picked, go)?;
        let Gathered { files, left } = gathered;
        Ok(Many {
            imports: self.clone(),
            files: files.into(),
            left,
            project: self.host.store(),
        })
    }

    /// Opens `from` and asks who may read it.
    fn many_file(&self, from: From, go: Go<'_>) -> Result<ManyFile, ImportError> {
        let name = from.name();
        let opened = from.clone().opened().and_then(|file| Ok((file.size(), self.offers(&file, go)?)));
        match opened {
            Ok((size, offered)) => Ok(ManyFile { name, size, offered: Ok(offered), from }),
            Err(ImportError::Cancelled) => Err(ImportError::Cancelled),
            Err(error) => Ok(ManyFile { name, size: Bytes::new(0), offered: Err(error.to_string()), from }),
        }
    }
}

impl From {
    fn name(&self) -> String {
        match self {
            #[cfg(not(target_arch = "wasm32"))]
            Self::Disk(path) => name_of(path),
            Self::Held(file) => file.name().to_owned(),
        }
    }
}

/// The files of an import as they are opened.
struct Gathered {
    files: Vec<ManyFile>,
    left: LeftOut,
}

impl Gathered {
    fn is_full(&self) -> bool {
        self.files.len() as u64 >= u64::from(FILES_MAX.get())
    }

    /// Opens all of `picked`, the files of a folder in its place.
    fn all(&mut self, imports: &Imports, picked: Vec<From>, go: Go<'_>) -> Result<(), ImportError> {
        #[cfg(not(target_arch = "wasm32"))]
        let mut walk = Walk::default();
        for from in picked {
            #[cfg(not(target_arch = "wasm32"))]
            if let From::Disk(path) = &from
                && path.is_dir()
            {
                match walk.files(path) {
                    Ok(files) => self.of_folder(imports, files, go)?,
                    Err(_) if self.is_full() => self.left.over.push(name_of(path)),
                    Err(error) => {
                        let (name, offered) = (name_of(path), Err(ImportError::Source(error).to_string()));
                        self.files.push(ManyFile { name, size: Bytes::new(0), offered, from });
                    }
                }
                continue;
            }
            if self.is_full() {
                self.left.over.push(from.name());
            } else {
                self.files.push(imports.many_file(from, go)?);
            }
        }
        #[cfg(not(target_arch = "wasm32"))]
        {
            (self.left.others, self.left.cut) = (walk.others, walk.cut);
        }
        Ok(())
    }

    /// Opens those `files` of a folder that a reader knows. One that does not open is no file nobody knows, so it is kept.
    #[cfg(not(target_arch = "wasm32"))]
    fn of_folder(&mut self, imports: &Imports, files: Vec<From>, go: Go<'_>) -> Result<(), ImportError> {
        for from in files {
            if self.is_full() {
                self.left.over.push(from.name());
                continue;
            }
            let file = imports.many_file(from, go)?;
            let is_known = file
                .offered
                .as_ref()
                .map_or(true, |offered| offered.readers.iter().any(|reader| knows(reader, &file.name)));
            if is_known {
                self.files.push(file);
            } else {
                self.left.unknown.push(file.name);
            }
        }
        Ok(())
    }
}

/// Whether `reader` knows the file called `name` and finds tables in it: a sound, a capture or a CAN log is imported on its own. Any text may be a
/// table, so one that is not sure knows only files that end as its own do: the notes and programs beside a measurement are
/// not taken for one.
#[cfg(not(target_arch = "wasm32"))]
fn knows(reader: &ReaderOffer, name: &str) -> bool {
    if [
        sound_reader(),
        raw_sound_reader(),
        packets_reader(),
        can_log_reader(),
        mcap_reader(),
        vcd_reader(),
        fst_reader(),
        ghw_reader(),
        sigrok_reader(),
        saleae_reader(),
    ]
    .contains(&reader.id)
    {
        return false;
    }
    let name = name.to_lowercase();
    let ends = |extension: &String| {
        let before = name.strip_suffix(&extension.to_lowercase()).and_then(|before| before.strip_suffix('.'));
        !extension.is_empty() && before.is_some()
    };
    match reader.sure {
        Sure::Sure => true,
        Sure::Perhaps => reader.info.extensions.iter().any(ends),
        Sure::No | Sure::Unknown(_) => false,
    }
}

impl Many {
    /// The files, in the order they were given; those of a folder by name.
    pub fn files(&self) -> &[ManyFile] {
        &self.files
    }

    /// What was given and is not among them.
    pub fn left_out(&self) -> &LeftOut {
        &self.left
    }

    fn file(&self, at: Index<Item, u32>) -> Option<&ManyFile> {
        self.files.get(usize::try_from(at.get()).ok()?)
    }

    fn sizes(&self, files: impl Iterator<Item = Index<Item, u32>>) -> Bytes<u64> {
        let sizes = files.filter_map(|at| self.file(at)).map(|file| file.size);
        sizes.fold(Bytes::new(0), Bytes::saturating_add)
    }

    /// What the person is told before all of the files at `files` are taken in.
    pub fn weigh(&self, files: &[Index<Item, u32>]) -> Running<Weighs> {
        self.imports.weigh(files.iter().filter_map(|at| Some(self.file(*at)?.from.clone())).collect())
    }

    /// Lets them have the room that is otherwise kept free: the person said so.
    pub fn let_fill(&self) {
        self.imports.let_fill();
    }

    /// The file at `at`, open again.
    fn opened(&self, at: Index<Item, u32>) -> Result<Picked, ImportError> {
        let none = || ImportError::Source(std::io::Error::new(std::io::ErrorKind::NotFound, "no such file was picked"));
        let file = self.file(at).ok_or_else(none)?;
        let Ok(offered) = &file.offered else { return Err(none()) };
        Ok(Picked {
            imports: self.imports.clone(),
            file: file.from.clone().opened()?,
            offered: offered.clone(),
            project: Arc::clone(&self.project),
        })
    }

    /// Does `work` for each of `files`, open again, one after the other, and gives what each comes to to `then`. A file that
    /// fails does not stop the others; [ImportError::Cancelled] is of `go` and ends all.
    fn each<A, T>(
        &self,
        (files, go): (Vec<(Index<Item, u32>, A)>, Go<'_>),
        begins: impl Fn(Index<Item, u32>),
        work: impl Fn(&Picked, A, Go<'_>) -> Result<T, ImportError>,
        then: impl Fn(Index<Item, u32>, Result<T, ImportError>),
    ) -> Result<(), ImportError> {
        let of = self.sizes(files.iter().map(|(at, _)| *at));
        let mut before = Bytes::new(0);
        for (at, asked) in files {
            begins(at);
            let along = Along { go, before, of };
            if along.go(NOTHING).is_break() {
                return Err(ImportError::Cancelled);
            }
            let came = self.opened(at).and_then(|file| work(&file, asked, &|now| along.go(now)));
            if matches!(came, Err(ImportError::Cancelled)) {
                return Err(ImportError::Cancelled);
            }
            then(at, came);
            before = before.saturating_add(self.sizes(core::iter::once(at)));
        }
        Ok(())
    }

    /// Looks at each of `files`, as it says.
    pub fn look(&self, files: Vec<(Index<Item, u32>, ReadAs)>) -> Several<Result<Looked, ImportError>> {
        let (many, shared) = (self.clone(), Shared::new());
        let tells = Arc::clone(&shared);
        let Imports { host, person, .. } = &self.imports;
        let running = away(host, *person, move |go| {
            let work = |file: &Picked, read_as: ReadAs, go: Go<'_>| file.look_now(&read_as, go);
            many.each((files, go), |at| tells.begins(at), work, |at, came| tells.came(at, came))?;
            Ok(Vec::new())
        });
        Several::new(running, shared)
    }

    /// Takes tables of each of `files` in, as one job. A file gives all tables that are asked of it or none, and one that fails
    /// does not stop the others. What is read is listed at the end in one step of undo, also where the job is stopped: the
    /// files that were read by then are taken in, and nothing comes of the others. Each file comes to its paths, or to why not.
    ///
    /// # Errors
    ///
    /// [NotBegun]; what goes wrong later is in the answer.
    pub fn take_in(&self, files: Vec<(Index<Item, u32>, TakeIn)>) -> Result<Several<Result<Vec<String>, String>>, NotBegun> {
        let (many, shared, told) = (self.clone(), Shared::new(), Told::new());
        let tells = Arc::clone(&shared);
        let Imports { host, person, .. } = &self.imports;
        let person = *person;
        let (_job, answer) = begin((host, &self.project), person, Arc::clone(&told), move |host, go| {
            let batch = RefCell::new(Batch::new((host, &many.project), person, &tells));
            let work = |file: &Picked, new: TakeIn, go: Go<'_>| {
                let (paths, is_replacing) = (batch.borrow().free(&new)?, new.is_replacing);
                Ok(Read::new(paths, is_replacing, file.read(new, host, Later, go)?))
            };
            let ended = many.each((files, go), |at| tells.begins(at), work, |at, came| batch.borrow_mut().came(at, came));
            batch.into_inner().list(ended.is_err())
        })?;
        Ok(Several::new(Running::import(told, answer), shared))
    }
}

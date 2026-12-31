//! Who may take a file (DATA-15).

use super::error::ImportError;
use super::importer::Importer;
use super::module_error::{ended, name_of, run_error};
use super::opened::{Offered, ReaderId, ReaderOffer};
use super::together::{Came, together};
use super::wait::{Go, Whole, wait_for};
use crate::files::media_type;
use core::cmp::Reverse;
use core::ops::ControlFlow;
use eventfull_reader_api::{FileHeadOwned, GuessOwned, ReaderInfoOwned, SignatureOwned, Sure};
use eventfull_table_api::sentence;
use eventfull_table_host::recognise;
use std::io;
use sw_modules::{Kept, ReaderModule, kept_as};
use wire_weaver::CallContext;
use ww_si::Index;

/// How well a file fits a reader, the better the greater.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Fits {
    /// The reader says it is not its own, or could not be asked.
    Not,
    /// It may be, by its name or as the reader guesses.
    Perhaps,
    /// Its first bytes are those of the format, or the reader is sure.
    Well,
}

/// The place of an offer among the others: compared field by field, the greater first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct Rank {
    fits: Fits,
    has_signature: bool,
    is_sure: bool,
    has_extension: bool,
}

/// What the app sees by itself, without asking the module.
#[derive(Debug, Clone, Copy)]
struct Seen {
    has_signature: bool,
    has_extension: bool,
}

impl Seen {
    fn of(info: &ReaderInfoOwned, head: &FileHeadOwned) -> Self {
        let name = head.file.name.to_lowercase();
        let ends = |extension: &String| {
            let before = name.strip_suffix(&extension.to_lowercase()).and_then(|before| before.strip_suffix('.'));
            !extension.is_empty() && before.is_some()
        };
        Self {
            has_signature: info.signatures.iter().any(|signature| is_in(signature, &head.head)),
            has_extension: info.extensions.iter().any(ends),
        }
    }

    /// What the app says of a reader that says nothing itself; `None` where nothing speaks for it.
    fn guess(self) -> Option<(Sure, &'static str)> {
        if self.has_signature {
            Some((Sure::Perhaps, "The file starts as the files of this reader do."))
        } else if self.has_extension {
            Some((Sure::Perhaps, "The name of the file ends as those of this reader do."))
        } else {
            None
        }
    }

    const fn rank(self, sure: Sure) -> Rank {
        let is_sure = matches!(sure, Sure::Sure);
        let fits = match sure {
            Sure::Sure => Fits::Well,
            Sure::Perhaps if self.has_signature => Fits::Well,
            Sure::Perhaps => Fits::Perhaps,
            Sure::No | Sure::Unknown(_) => Fits::Not,
        };
        Rank {
            fits,
            has_signature: self.has_signature,
            is_sure,
            has_extension: self.has_extension,
        }
    }
}

/// What the file that `head` begins is to a project that keeps it. An empty one is nothing that could be shown.
fn kept(head: &FileHeadOwned) -> Kept {
    if head.head.is_empty() {
        return Kept::Unknown;
    }
    kept_as(media_type(&head.file.name, &head.head))
}

/// Whether the bytes of `signature` are at their place in `head`. One without bytes says nothing.
fn is_in(signature: &SignatureOwned, head: &[u8]) -> bool {
    let from = usize::try_from(signature.at).unwrap_or(usize::MAX);
    let there = head.get(from..).unwrap_or_default();
    !signature.bytes.is_empty() && there.starts_with(&signature.bytes)
}

impl Importer {
    /// Which readers of the modules `in_use` may take the file that `head` begins, the best first.
    ///
    /// A reader whose bytes are in the head stands before one that goes by the extension, and one that says why the file is
    /// not its own stands last. [Offered::best] is there only where one fits better than every other, and never a program with
    /// the network: a window looks with the best by itself.
    ///
    /// A program with the network is not asked: it would get bytes of a file the person did not give it. Its readers are
    /// offered by what the app sees. A module that fails keeps no other from being offered: its readers stand last, with
    /// what went wrong.
    ///
    /// Several are asked at the same time, and all together have as long as one answer may take: a silent module delays a file
    /// by that at most, and is offered as one that failed. One whose turn never came is offered as not asked. `go` is asked
    /// many times a second, and [ControlFlow::Break] stops it.
    ///
    /// It waits for processes: never call it in a frame of the native app.
    ///
    /// # Errors
    ///
    /// [ImportError::Source] for a head that is none: a name with a folder in it, or not as many bytes as there must be;
    /// [ImportError::Cancelled] of `go`.
    pub fn offers(&self, in_use: &[ReaderModule], head: &FileHeadOwned, go: &dyn Fn() -> ControlFlow<()>) -> Result<Offered, ImportError> {
        if let Err(breach) = head.check() {
            return Err(ImportError::Source(io::Error::new(io::ErrorKind::InvalidInput, breach.to_string())));
        }
        let ask = |module: &ReaderModule, go: Go<'_>| self.guesses(module, head, go);
        let whole = Whole::new(self.offers_max, &self.clock);
        let answers = together(in_use, &ask, go, &whole).ok_or(ImportError::Cancelled)?;
        let offers = in_use.iter().zip(answers).flat_map(|(module, came)| offers_of(module, head, &came));
        let mut ranked: Vec<_> = offers.collect();
        // those of one rank stay in the order of the modules, the app's own first
        ranked.sort_by_key(|(rank, _)| Reverse(*rank));
        let fits = |at: usize| ranked.get(at).map_or(Fits::Not, |(rank, _)| rank.fits);
        let has_network = ranked.first().is_some_and(|(_, offer)| offer.has_network);
        let best = (fits(0) > fits(1) && !has_network).then(|| Index::new(0));
        Ok(Offered {
            readers: ranked.into_iter().map(|(_, offer)| offer).collect(),
            best,
            kept: kept(head),
        })
    }

    /// What the readers of `module` take the file for; nothing of a program that is not asked.
    fn guesses(&self, module: &ReaderModule, head: &FileHeadOwned, go: Go<'_>) -> Result<Vec<GuessOwned>, ImportError> {
        if module.is_program && module.has_network {
            return Ok(Vec::new());
        }
        let started = self.open(module, self.patience, go)?;
        let cx = CallContext::local();
        let guesses = wait_for(recognise(&*started, &cx, &module.offers, head), self.patience, go);
        guesses.map_err(|error| ended(module, error))?.map_err(|error| run_error(module, error))
    }
}

/// The readers of `module`, of which this `came`, each with its rank.
fn offers_of(module: &ReaderModule, head: &FileHeadOwned, came: &Came<Result<Vec<GuessOwned>, ImportError>>) -> Vec<(Rank, ReaderOffer)> {
    let no = |reason: &str| (Sure::No, reason.to_owned());
    let offer = |(at, info): (usize, &ReaderInfoOwned)| {
        let seen = Seen::of(info, head);
        let (sure, reason) = match came {
            Came::Answer(Ok(guesses)) => match guesses.iter().find(|guess| usize::from(guess.reader) == at) {
                Some(guess) => (guess.sure, sentence(&guess.reason)),
                None => seen.guess().map(|(sure, reason)| (sure, reason.to_owned()))?,
            },
            Came::Answer(Err(error)) => (Sure::No, sentence(&format!("It could not be asked: {error}."))),
            Came::Late => no("It gave no answer before the time for all modules was over."),
            Came::NotAsked => no("It was not asked: the time for all modules was over before its turn."),
            Came::Lost => no("It could not be asked."),
        };
        Some((seen.rank(sure), offer_of(module, info, (sure, reason))))
    };
    module.offers.iter().enumerate().filter_map(offer).collect()
}

fn offer_of(module: &ReaderModule, info: &ReaderInfoOwned, (sure, reason): (Sure, String)) -> ReaderOffer {
    let group = |id: &String| module.groups.iter().find(|group| group.id == *id).cloned();
    ReaderOffer {
        id: ReaderId { module: module.id.clone(), reader: info.id.clone() },
        info: info.clone(),
        module_label: name_of(module),
        is_program: module.is_program,
        has_network: module.is_program && module.has_network,
        groups: info.settings.iter().filter_map(group).collect(),
        sure,
        reason,
    }
}

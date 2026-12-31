//! What an install, a renewal and a removal do, place by place.
//!
//! Each step looks again at what it is about to change, and makes only what is new: a link and a file that is there already
//! are never replaced. The record is written before, so a step that is cut short leaves nothing the app does not know.

use crate::copy::{self, Text};
use crate::look::{Look, Spot, State, look};
use crate::record::{Made, Means, RECORD_FILE, Record, lock};
use crate::{Offer, PersonsHand, Skill, SkillError};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// What was done at a place.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Done {
    /// The skill was put there, of this release.
    Made(String),
    /// What the app had made there is of this release now.
    Renewed(String),
    /// What the app had made there was taken away.
    Removed,
    /// Nothing, for this reason.
    Left(String),
}

/// One place after a step.
#[derive(Debug)]
pub struct Step {
    /// The place as it was before.
    pub spot: Spot,
    /// What was done, or why it failed.
    pub done: Result<Done, SkillError>,
}

impl Step {
    /// What was done there, as a line for the person.
    #[must_use]
    pub fn told(&self) -> String {
        let path = self.spot.path.display();
        match &self.done {
            Ok(Done::Made(release)) => format!("{path}: installed, of release {release}"),
            Ok(Done::Renewed(release)) => format!("{path}: now of release {release}"),
            Ok(Done::Removed) => format!("{path}: removed"),
            Ok(Done::Left(why)) => format!("{path}: {why}"),
            Err(error) => format!("{path}: not changed as it should be: {error}"),
        }
    }
}

impl Skill {
    /// Puts the skill where `shown` says it would, and renews what the app made of another release. What is somebody else's is
    /// left, and told in its step.
    ///
    /// # Errors
    ///
    /// There is no skill to install, or something changed since `shown`: nothing is written then.
    pub fn install(&self, _: &PersonsHand, shown: &Look) -> Result<Vec<Step>, SkillError> {
        let offer = self.offer.as_ref().map_err(|why| SkillError::NotOffered(why.clone()))?;
        let _held = lock(&self.root)?;
        let mut record = Record::read(&self.root)?;
        let look = look(self, &record)?;
        if look != *shown {
            return Err(SkillError::Changed);
        }
        let step = |spot: &Spot| {
            let done = match &spot.state {
                State::Free { makes } => self.make(&mut record, (spot, makes), offer),
                State::Made { is_current: false, .. } => self.lead(&mut record, spot, offer),
                _ => Ok(Done::Left(look.told(spot))),
            };
            Step { spot: spot.clone(), done }
        };
        Ok(look.spots.iter().map(step).collect())
    }

    /// Takes away what the app made. What is somebody else's is left, and told in its step.
    ///
    /// # Errors
    ///
    /// The home folder, a folder or the record does not read, or something changed since `shown`: nothing is changed then.
    pub fn remove(&self, _: &PersonsHand, shown: &Look) -> Result<Vec<Step>, SkillError> {
        if self.look()? != *shown {
            return Err(SkillError::Changed);
        }
        self.take_all_away()
    }

    /// Takes away what the app made, as the install itself is removed: a link to it would lead nowhere.
    ///
    /// # Errors
    ///
    /// The home folder, a folder or the record does not read.
    pub fn remove_with_the_install(&self) -> Result<Vec<Step>, SkillError> {
        self.take_all_away()
    }

    /// Leads what the app itself made to the release that counts now; the places that changed or could not. It adds nothing: a link
    /// that the person took away stays away.
    ///
    /// # Errors
    ///
    /// The home folder, a folder or the record does not read.
    pub fn renew(&self) -> Result<Vec<Step>, SkillError> {
        // most installs never made anything: then this is one look for a file
        let (Ok(offer), true) = (&self.offer, self.has_record()) else {
            return Ok(Vec::new());
        };
        let _held = lock(&self.root)?;
        let mut record = Record::read(&self.root)?;
        let look = look(self, &record)?;
        self.forget_gone(&mut record, &look)?;
        let is_old = |spot: &&Spot| matches!(spot.state, State::Made { is_current: false, .. });
        let step = |spot: &Spot| Step { spot: spot.clone(), done: self.lead(&mut record, spot, offer) };
        Ok(look.spots.iter().filter(is_old).map(step).collect())
    }

    /// Whether the app ever made something from this install.
    fn has_record(&self) -> bool {
        fs::symlink_metadata(self.root.join(RECORD_FILE)).is_ok()
    }

    fn take_all_away(&self) -> Result<Vec<Step>, SkillError> {
        if !self.has_record() {
            return Ok(Vec::new());
        }
        let _held = lock(&self.root)?;
        let mut record = Record::read(&self.root)?;
        let look = look(self, &record)?;
        self.forget_gone(&mut record, &look)?;
        let step = |spot: &Spot| {
            let done = match &spot.state {
                State::Made { .. } => self.unmake(&mut record, spot),
                State::Free { .. } | State::NotSetUp(_) => Ok(Done::Left("nothing is there".to_owned())),
                State::Foreign(_) | State::Closed(_) => Ok(Done::Left(look.told(spot))),
            };
            Step { spot: spot.clone(), done }
        };
        Ok(look.spots.iter().map(step).collect())
    }

    /// Forgets what the app made where nothing is any more: the same thing there later is somebody else's.
    fn forget_gone(&self, record: &mut Record, look: &Look) -> Result<(), SkillError> {
        let before = record.made.len();
        for spot in look.spots.iter().filter(|spot| matches!(spot.state, State::Free { .. })) {
            record.keep_only(&spot.path, None);
        }
        if record.made.len() == before {
            return Ok(());
        }
        record.write(&self.root)
    }

    /// Makes the folders `makes`, then the skill at `spot`.
    fn make(&self, record: &mut Record, (spot, makes): (&Spot, &[PathBuf]), offer: &Offer) -> Result<Done, SkillError> {
        for folder in makes {
            fs::create_dir(folder).map_err(SkillError::at(folder))?;
        }
        let (made, texts) = self.planned(&spot.path, offer)?;
        // what an older record says was here is gone
        record.keep_only(&spot.path, None);
        record.made.push(made.clone());
        record.write(&self.root)?;
        self.put(record, &made, &texts)?;
        Ok(Done::Made(offer.release.clone()))
    }

    /// Puts the skill of `offer` in the place of what the app made at `spot`.
    fn lead(&self, record: &mut Record, spot: &Spot, offer: &Offer) -> Result<Done, SkillError> {
        let old = as_recorded(record, &spot.path)?;
        let (made, texts) = self.planned(&spot.path, offer)?;
        // a copy with a file missing is made again of the same release: one line is enough
        if made != old {
            record.made.push(made.clone());
        }
        record.write(&self.root)?;
        if let Err(error) = take_away(&old) {
            // what is left of the old one is still told as the app's
            record.keep_only(&spot.path, Some(&old));
            record.write(&self.root)?;
            return Err(error);
        }
        self.put(record, &made, &texts)?;
        record.keep_only(&spot.path, Some(&made));
        record.write(&self.root)?;
        Ok(Done::Renewed(offer.release.clone()))
    }

    /// Takes away what the app made at `spot`, then its line in the record.
    fn unmake(&self, record: &mut Record, spot: &Spot) -> Result<Done, SkillError> {
        take_away(&as_recorded(record, &spot.path)?)?;
        record.keep_only(&spot.path, None);
        record.write(&self.root)?;
        Ok(Done::Removed)
    }

    /// The line of the record for the skill of `offer` at `path`, and the files of a copy.
    fn planned(&self, path: &Path, offer: &Offer) -> Result<(Made, Vec<Text>), SkillError> {
        let texts = match self.means {
            Means::Link => Vec::new(),
            Means::Copy => copy::marked(copy::texts(&offer.folder)?, &offer.release),
        };
        let made = Made {
            path: path.to_owned(),
            means: self.means,
            release: offer.release.clone(),
            from: offer.folder.clone(),
            files: copy::made(&texts),
        };
        Ok((made, texts))
    }

    /// Makes what the line `made` of `record` says. Where that fails, what came of it is taken away again, and the line with it.
    fn put(&self, record: &mut Record, made: &Made, texts: &[Text]) -> Result<(), SkillError> {
        let put = match made.means {
            Means::Link => link(&made.from, &made.path).map_err(SkillError::at(&made.path)),
            Means::Copy => copy::write(&made.path, texts),
        };
        let Err(error) = put else { return Ok(()) };
        // somebody else's thing that came there meanwhile is not as recorded, so it stays
        let is_ours = is_as_recorded(made);
        if !is_ours || take_away(made).is_ok() {
            record.keep_only(&made.path, None);
            record.write(&self.root)?;
        }
        Err(error)
    }
}

/// Makes the link `at` that leads to `to`; it fails where something is there.
#[cfg(unix)]
fn link(to: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(to, at)
}

/// Links are made on Unix alone: see [Means::HERE].
#[cfg(not(unix))]
fn link(_to: &Path, _at: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// Whether what is at the path of `made` is what the app made there.
fn is_as_recorded(made: &Made) -> bool {
    match made.means {
        Means::Link => fs::read_link(&made.path).is_ok_and(|leads_to| leads_to == made.from),
        Means::Copy => crate::skill::is_folder(&made.path) && copy::is_as_made(&made.path, &made.files),
    }
}

/// The line of `record` for what is at `path` right now.
fn as_recorded(record: &Record, path: &Path) -> Result<Made, SkillError> {
    record.at(path).find(|made| is_as_recorded(made)).cloned().ok_or(SkillError::Changed)
}

/// Takes away what the app `made`, looked at once more just before.
fn take_away(made: &Made) -> Result<(), SkillError> {
    if !is_as_recorded(made) {
        return Err(SkillError::Changed);
    }
    match made.means {
        // the link itself goes, never what it leads to
        Means::Link => fs::remove_file(&made.path).map_err(SkillError::at(&made.path)),
        Means::Copy => copy::take_away(&made.path, &made.files),
    }
}

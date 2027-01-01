//! A home folder and an install with releases, each in a scratch folder.

use std::fs;
use std::path::{Path, PathBuf};
use sw_agent_skill::{Done, Look, Means, PersonsHand, Reader, SKILL_FOLDER, Skill, State, Step};

/// The two releases of the tests.
pub(crate) const OLD: &str = "0.1.0-aaaaaaa";
pub(crate) const NEW: &str = "0.2.0-bbbbbbb";

/// A home with `~/.claude`, and an install that keeps [OLD] and [NEW].
pub(crate) struct Bench {
    scratch: tempfile::TempDir,
    pub(crate) means: Means,
}

impl Bench {
    pub(crate) fn new(means: Means) -> Self {
        let bench = Self { scratch: tempfile::tempdir().expect("a scratch folder"), means };
        fs::create_dir_all(bench.home().join(".claude")).expect("a home");
        for release in [OLD, NEW] {
            let skill = bench.release(release).join(SKILL_FOLDER);
            fs::create_dir_all(skill.join("references")).expect("a release");
            fs::write(skill.join("SKILL.md"), format!("the skill of {release}\n")).expect("a skill");
            fs::write(skill.join("references/scripts.md"), "scripts\n").expect("a reference");
        }
        bench
    }

    pub(crate) fn home(&self) -> PathBuf {
        self.scratch.path().join("home")
    }

    pub(crate) fn root(&self) -> PathBuf {
        self.scratch.path().join("install")
    }

    pub(crate) fn release(&self, release: &str) -> PathBuf {
        self.root().join("releases").join(release)
    }

    /// The place that agents share.
    pub(crate) fn shared(&self) -> PathBuf {
        self.home().join(".agents/skills/scopewright")
    }

    /// The place of Claude Code.
    pub(crate) fn claude(&self) -> PathBuf {
        self.home().join(".claude/skills/scopewright")
    }

    /// The skill while `release` counts.
    pub(crate) fn skill(&self, release: &str) -> Skill {
        self.skill_in(self.home(), release)
    }

    /// The same, for another `home`.
    pub(crate) fn skill_in(&self, home: PathBuf, release: &str) -> Skill {
        Skill::new(home, self.root(), Some((release, &self.release(release)))).by(self.means)
    }

    /// The person installs while `release` counts.
    pub(crate) fn install(&self, release: &str) -> Vec<Step> {
        let skill = self.skill(release);
        let shown = skill.look().expect("a look");
        skill.install(&hand(), &shown).expect("an install")
    }

    /// The person has it removed while `release` counts.
    pub(crate) fn remove(&self, release: &str) -> Vec<Step> {
        let skill = self.skill(release);
        let shown = skill.look().expect("a look");
        skill.remove(&hand(), &shown).expect("a removal")
    }

    /// What an agent reads at `place`.
    pub(crate) fn read(place: &Path) -> String {
        fs::read_to_string(place.join("SKILL.md")).unwrap_or_else(|error| panic!("{}: {error}", place.display()))
    }
}

/// The hand of the person of the tests.
pub(crate) fn hand() -> PersonsHand {
    PersonsHand::at_a_terminal()
}

/// How the place of `reader` stands.
pub(crate) fn state(look: &Look, reader: Reader) -> &State {
    &look.spots.iter().find(|spot| spot.reader == reader).expect("each reader has a place").state
}

/// What was done at each place, in the order of [Reader::ALL].
pub(crate) fn done(steps: &[Step]) -> Vec<&Done> {
    steps.iter().map(|step| step.done.as_ref().unwrap_or_else(|error| panic!("{error}"))).collect()
}

/// Every path below `folder` with what is in it, to see that nothing changed; a link by where it leads.
pub(crate) fn everything(folder: &Path) -> Vec<(PathBuf, String)> {
    let mut all = Vec::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("a folder") {
            let path = entry.expect("an entry").path();
            let kind = fs::symlink_metadata(&path).expect("it is there");
            let what = if kind.is_symlink() {
                format!("-> {}", fs::read_link(&path).expect("a link").display())
            } else if kind.is_dir() {
                folders.push(path.clone());
                "a folder".to_owned()
            } else {
                fs::read_to_string(&path).expect("a text")
            };
            all.push((path, what));
        }
    }
    all.sort();
    all
}

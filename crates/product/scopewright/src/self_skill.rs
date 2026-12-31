//! `scopewright self skill` (AI-47): where the skill for coding agents is, its install and its removal, asked for by a person
//! at a terminal; and the renewal of what was installed, when the release changes and when the app starts.
//!
//! The folders it writes into steer the person's other agents. So an install and a removal need an answer typed at a terminal,
//! and no option gives it. No command of the app does either.

use crate::cli::Root;
use crate::install::SelfError;
use clap::Subcommand;
use core::fmt;
use std::io::{self, BufRead, IsTerminal as _, Read as _, Write};
use std::path::PathBuf;
use sw_agent_skill::{Done, Look, PersonsHand, Skill, SkillError, Step};
use ve_launch::Launched;
use ve_release::layout::Layout;

/// Most bytes of an answer.
const ANSWER_BYTES_MAX: u64 = 64;
/// The answer that lets something be written.
const YES: &str = "yes";
/// The variables that agents set for the programs they start.
const AGENTS: [&str; 4] = [sw_agent::TILE_VARIABLE, "CLAUDECODE", "GEMINI_CLI", "CODEX_SANDBOX"];

/// What `self skill` takes.
#[derive(Debug, PartialEq, Eq, clap::Args)]
#[command(
    after_help = "The skill tells coding agents what Scopewright can do for them. It is part of each release. Installed, it stays at the \
                  release in use, also after an update or a switch.\n\n\
                  Examples:\n  scopewright self skill            where it is, and what an install would write\n  \
                  scopewright self skill install    put it into the folders of your agents, after a question\n  \
                  scopewright self skill remove     take it away again, after a question"
)]
pub struct SkillArgs {
    #[command(subcommand)]
    command: Option<SkillCommand>,
    #[command(flatten)]
    pub(crate) root: Root,
}

/// What `self skill` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
enum SkillCommand {
    /// Put the skill into the folders of your agents; it shows them and asks first
    #[command(
        after_help = "Only a person at a terminal can answer the question, so no agent and no script installs it. What Scopewright did not \
                      make is left as it is.\n\nExamples:\n  scopewright self skill install"
    )]
    Install,
    /// Take away what Scopewright put there; it shows the places and asks first
    #[command(after_help = "What Scopewright did not make stays.\n\nExamples:\n  scopewright self skill remove")]
    Remove,
}

/// Why the skill was not looked for or changed.
#[derive(Debug)]
pub enum NotDone {
    /// A folder, a file or the record is in the way.
    Skill(SkillError),
    /// Refused, for this reason.
    Refused(String),
    /// The console could not be read or written.
    Console(io::Error),
}

impl fmt::Display for NotDone {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Skill(e) => write!(f, "{e}"),
            Self::Refused(why) => f.write_str(why),
            Self::Console(e) => write!(f, "the console: {e}"),
        }
    }
}

impl core::error::Error for NotDone {
    fn source(&self) -> Option<&(dyn core::error::Error + 'static)> {
        match self {
            Self::Skill(e) => Some(e),
            Self::Console(e) => Some(e),
            Self::Refused(_) => None,
        }
    }
}

impl From<SkillError> for NotDone {
    fn from(e: SkillError) -> Self {
        Self::Skill(e)
    }
}

/// Where the question is asked.
pub(crate) struct Asker<'a> {
    /// Why nobody can be asked here.
    off: Option<String>,
    input: &'a mut dyn BufRead,
}

impl<'a> Asker<'a> {
    /// The terminal of this process, read from `input`.
    fn of_process(input: &'a mut dyn BufRead) -> Self {
        let agent = AGENTS.into_iter().find(|name| std::env::var_os(name).is_some_and(|value| !value.is_empty()));
        let off = if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
            Some(
                "only a person at a terminal can do this: run it in a terminal of your own, or use the button in Settings, Agents"
                    .to_owned(),
            )
        } else {
            agent.map(|name| {
                format!("an agent runs this terminal ({name} is set), and only a person can do this: run it in a terminal of your own")
            })
        };
        Self { off, input }
    }

    /// Asks `question`; the person's hand where they typed yes.
    fn ask(&mut self, question: &str, out: &mut dyn Write) -> io::Result<Option<PersonsHand>> {
        write!(out, "{question} Type {YES} to go on: ")?;
        out.flush()?;
        let mut answer = String::new();
        (&mut *self.input).take(ANSWER_BYTES_MAX).read_line(&mut answer)?;
        Ok((answer.trim() == YES).then(PersonsHand::at_a_terminal))
    }
}

/// Runs `self skill` on the install `layout`, asked at the terminal of this process.
///
/// # Errors
///
/// Nobody can be asked, there is nothing to install, or a folder or a file could not be read or changed.
pub(crate) fn run(args: &SkillArgs, layout: &Layout, out: &mut dyn Write) -> Result<(), SelfError> {
    let skill = of_install(layout)?;
    answer(args.command, &skill, (&mut Asker::of_process(&mut io::stdin().lock()), out))
}

/// Does `command`, or tells where the skill is.
fn answer(command: Option<SkillCommand>, skill: &Skill, (asker, out): (&mut Asker<'_>, &mut dyn Write)) -> Result<(), SelfError> {
    let Some(command) = command else {
        let look = skill.look()?;
        show(&look, out)?;
        let next = match (look.no_install(), look.no_remove()) {
            (None, _) => "next: scopewright self skill install",
            (Some(_), None) => "to take it away: scopewright self skill remove",
            (Some(_), Some(_)) => return Ok(()),
        };
        return line(out, next);
    };
    if let Some(why) = &asker.off {
        return Err(NotDone::Refused(why.clone()).into());
    }
    let look = skill.look()?;
    show(&look, out)?;
    match command {
        SkillCommand::Install => install(skill, &look, (asker, out)),
        SkillCommand::Remove => remove(skill, &look, (asker, out)),
    }
}

/// Installs what `look` showed, once the person said yes.
fn install(skill: &Skill, look: &Look, (asker, out): (&mut Asker<'_>, &mut dyn Write)) -> Result<(), SelfError> {
    if let Some(why) = look.no_install() {
        // there already is what was asked for; nothing there is a failure
        return if look.offer.is_ok() && look.no_remove().is_none() {
            line(out, &why)
        } else {
            Err(NotDone::Refused(why).into())
        };
    }
    let question = "Your agents read these folders at each start. Write there what is said above?";
    match asker.ask(question, out).map_err(NotDone::Console)? {
        Some(hand) => told(&skill.install(&hand, look)?, out),
        None => line(out, "nothing was written"),
    }
}

/// Takes away what the app made, once the person said yes.
fn remove(skill: &Skill, look: &Look, (asker, out): (&mut Asker<'_>, &mut dyn Write)) -> Result<(), SelfError> {
    if let Some(why) = look.no_remove() {
        return line(out, why);
    }
    match asker.ask("Take away what Scopewright installed there?", out).map_err(NotDone::Console)? {
        Some(hand) => told(&skill.remove(&hand, look)?, out),
        None => line(out, "nothing was taken away"),
    }
}

/// Writes where the skill comes from, and how each place stands.
fn show(look: &Look, out: &mut dyn Write) -> Result<(), SelfError> {
    match &look.offer {
        Ok(offer) => line(out, &format!("the skill of release {}: {}", offer.release, offer.folder.display()))?,
        Err(why) => line(out, why)?,
    }
    for spot in &look.spots {
        line(out, &format!("{} ({}): {}", spot.path.display(), spot.reader.name(), look.told(spot)))?;
    }
    Ok(())
}

/// Writes what was done at each place; an error where one failed.
fn told(steps: &[Step], out: &mut dyn Write) -> Result<(), SelfError> {
    for step in steps {
        line(out, &step.told())?;
    }
    if steps.iter().any(|step| step.done.is_err()) {
        return Err(NotDone::Refused("not every place was changed; what is said above tells why".to_owned()).into());
    }
    Ok(())
}

fn line(out: &mut dyn Write, text: &str) -> Result<(), SelfError> {
    Ok(writeln!(out, "{text}").map_err(NotDone::Console)?)
}

/// The skill of the current release of the install `layout`.
fn of_install(layout: &Layout) -> Result<Skill, SelfError> {
    let current = layout.state()?.current;
    let release = current.as_ref().map(|id| (id.as_str(), layout.release_dir(id)));
    let release = release.as_ref().map(|(name, folder)| (*name, folder.as_path()));
    Ok(Skill::new(home(), layout.root().to_owned(), release))
}

/// The person's home folder; an empty path, which no folder has, where the system names none.
fn home() -> PathBuf {
    std::env::home_dir().unwrap_or_default()
}

/// Leads what was installed to the release that `layout` made current, and says so. A failure is a warning: the release is
/// switched all the same, and the app tries again at its next start.
pub(crate) fn follow(layout: &Layout, out: &mut dyn Write) -> Result<(), SelfError> {
    let steps = of_install(layout).and_then(|skill| Ok(skill.renew()?));
    say_steps(steps, out)
}

/// Takes away what was installed, before the install `layout` itself goes.
#[cfg(target_os = "linux")]
pub(crate) fn leave(layout: &Layout, out: &mut dyn Write) -> Result<(), SelfError> {
    let steps = of_install(layout).and_then(|skill| Ok(skill.remove_with_the_install()?));
    say_steps(steps, out)
}

/// Writes the `steps` that changed something or failed.
fn say_steps(steps: Result<Vec<Step>, SelfError>, out: &mut dyn Write) -> Result<(), SelfError> {
    let steps = match steps {
        Ok(steps) => steps,
        Err(error) => return line(out, &format!("warning: the skill for agents was not changed: {error}")),
    };
    for step in steps.iter().filter(|step| !matches!(step.done, Ok(Done::Left(_)))) {
        line(out, &format!("the skill for agents, {}", step.told()))?;
    }
    Ok(())
}

/// The skill as the app that starts now has it.
pub(crate) struct AtStart {
    /// The skill of the release that runs; why there is none to install otherwise.
    pub(crate) skill: Result<Skill, String>,
    /// What was led to this release.
    pub(crate) notices: Vec<String>,
    /// What could not be.
    pub(crate) warnings: Vec<String>,
}

impl AtStart {
    /// Leads what was installed to the release that runs, `launched` by its launcher: an update, a switch and a rollback all end
    /// in a start. A program that no launcher started belongs to no install and changes nothing.
    pub(crate) fn of(launched: Option<&Launched>) -> Self {
        let Some(launched) = launched else {
            let why = "This Scopewright was not started from an install, so it has no skill that stays with it";
            return Self {
                skill: Err(why.to_owned()),
                notices: Vec::new(),
                warnings: Vec::new(),
            };
        };
        let folder = launched.install(sw_launch::LAUNCHER.program).release_dir(&launched.release);
        let skill = Skill::new(home(), launched.root.clone(), Some((launched.release.as_str(), &folder)));
        let (notices, warnings) = renewed(skill.renew());
        Self { skill: Ok(skill), notices, warnings }
    }
}

/// What to tell of a renewal: what it did, and what it could not.
fn renewed(steps: Result<Vec<Step>, SkillError>) -> (Vec<String>, Vec<String>) {
    let steps = match steps {
        Ok(steps) => steps,
        Err(error) => return (Vec::new(), vec![format!("The skill for agents was not brought to this release: {error}")]),
    };
    let (done, failed): (Vec<&Step>, Vec<&Step>) = steps.iter().partition(|step| step.done.is_ok());
    let text = |steps: Vec<&Step>| steps.into_iter().map(|step| format!("The skill for agents, {}", step.told())).collect();
    (text(done), text(failed))
}

#[cfg(test)]
mod tests {
    use super::{Asker, NotDone, SkillCommand, answer};
    use crate::install::SelfError;
    use std::fs;
    use std::path::{Path, PathBuf};
    use sw_agent_skill::{SKILL_FOLDER, Skill};

    /// A home folder and an install with one release, in `scratch`.
    fn skill(scratch: &Path) -> (Skill, PathBuf) {
        let (home, root) = (scratch.join("home"), scratch.join("install"));
        let release = root.join("releases/0.1.0-aaaaaaa");
        fs::create_dir_all(release.join(SKILL_FOLDER)).expect("a release");
        fs::write(release.join(SKILL_FOLDER).join("SKILL.md"), "the skill\n").expect("a skill");
        fs::create_dir(&home).expect("a home");
        let place = home.join(".agents/skills/scopewright");
        (Skill::new(home, root, Some(("0.1.0-aaaaaaa", &release))), place)
    }

    /// Runs `command` with the person typing `typed`; `off` says why nobody can be asked.
    fn typed(command: Option<SkillCommand>, skill: &Skill, (typed, off): (&str, Option<&str>)) -> (Result<(), SelfError>, String) {
        let mut out = Vec::new();
        let mut input = typed.as_bytes();
        let mut asker = Asker { off: off.map(str::to_owned), input: &mut input };
        let ran = answer(command, skill, (&mut asker, &mut out));
        (ran, String::from_utf8(out).expect("text"))
    }

    #[test]
    fn it_shows_what_it_writes_and_writes_after_a_yes_alone() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let (skill, place) = skill(scratch.path());
        for no in ["", "\n", "y\n", "no\n", "yes please\n"] {
            let (ran, said) = typed(Some(SkillCommand::Install), &skill, (no, None));
            ran.expect("a no is no failure");
            assert!(said.contains(&place.display().to_string()) && said.contains("nothing was written"), "{said}");
            assert!(fs::symlink_metadata(&place).is_err(), "{no:?}");
        }
        let (ran, said) = typed(Some(SkillCommand::Install), &skill, ("yes\n", None));
        ran.expect("installed");
        assert!(said.contains("installed, of release 0.1.0-aaaaaaa"), "{said}");
        assert!(place.join("SKILL.md").is_file());

        let (ran, said) = typed(None, &skill, ("", None));
        ran.expect("a look");
        assert!(said.contains("self skill remove"), "{said}");
        typed(Some(SkillCommand::Remove), &skill, ("no\n", None)).0.expect("a no is no failure");
        assert!(place.join("SKILL.md").is_file(), "not without a yes");
        typed(Some(SkillCommand::Remove), &skill, ("yes\n", None)).0.expect("removed");
        assert!(fs::symlink_metadata(&place).is_err());
    }

    #[test]
    fn where_nobody_can_be_asked_a_yes_does_not_count() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let (skill, place) = skill(scratch.path());
        for command in [SkillCommand::Install, SkillCommand::Remove] {
            let (ran, said) = typed(Some(command), &skill, ("yes\n", Some("no person here")));
            assert!(
                matches!(&ran, Err(SelfError::Skill(NotDone::Refused(why))) if why == "no person here"),
                "{ran:?} {said}"
            );
        }
        assert!(fs::symlink_metadata(&place).is_err());
    }

    #[test]
    fn an_install_with_no_free_place_fails_and_says_why() {
        let scratch = tempfile::tempdir().expect("a scratch folder");
        let (skill, place) = skill(scratch.path());
        fs::create_dir_all(&place).expect("a folder of somebody else");
        let (ran, said) = typed(Some(SkillCommand::Install), &skill, ("yes\n", None));
        assert!(matches!(ran, Err(SelfError::Skill(NotDone::Refused(_)))), "{ran:?}");
        assert!(said.contains("Move it away yourself"), "{said}");
    }
}

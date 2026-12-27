//! Runs that an entry of the timeline starts (SCR-13), for `sw_script_track`: what its script does, looked at without a
//! run, and a start that asks the entry's own agreement in place of what the person saw of the script by hand.

use super::listing::listed;
use super::{Read, Reply, ScriptHost, Scripting, ScriptsArea, texts};
use core::fmt;
use sw_api_types::{ActorId, Effects, SessionId};
use sw_script::shipped::is_shipped;
use sw_script::store::Name;
use sw_script::{Checked, check, effects};
use sw_script_api::{
    CallListId, CheckReportOwned, FindingOwned, ScriptErrorOwned, ScriptId, ScriptRunId, ScriptRunOn, ScriptRunSpec, ScriptTextOwned,
    ScriptUse, ScriptsError, Severity,
};
use sw_session_host::lock::locked;
use wire_weaver::CallContext;
use wire_weaver::call::CallError;

/// Where the devices' own commands lie.
const DEVICES: &str = "devices.";

/// Decides whether an entry's script may start as it is now.
pub(super) type May<'f> = Box<dyn FnOnce(&Look) -> bool + Send + 'f>;

/// Lets a run that stands ready go, when its script is still as it was.
type LetGo = Box<dyn FnOnce() -> Reply<ScriptRunId> + Send>;

/// What a script does, found without a run.
#[derive(Clone, Debug)]
pub struct Look {
    /// Its name.
    pub name: Name,
    /// What the check found; its `list` names the text and what it does.
    pub report: CheckReportOwned,
    /// Whether the text was written or run on this PC: one that came with a project is not.
    pub is_known: bool,
    /// Whether it comes with the app, letter by letter: play starts it without a question.
    pub is_shipped: bool,
}

/// How an entry's run starts.
pub struct Entering<'f> {
    /// Whether the script may start as it is now, asked once it is checked; refused with [ScriptsError::Unseen]. `None` asks
    /// what a run by hand asks.
    pub may: Option<May<'f>>,
    /// The list of its commands the person saw, as in `scripts.run`.
    pub seen: Option<CallListId>,
    /// Told the run's actor before the script does anything.
    pub joined: Box<dyn FnOnce(ActorId) + Send + 'f>,
}

impl Look {
    pub(super) fn of<H: ScriptHost>(host: &H, text: &ScriptTextOwned, checked: &Checked) -> Self {
        let list = texts::list_id(&text.text, &listed(&checked.calls));
        let no_marks = |_: &sw_script::Named| check::Marks { changed_by: None, is_new: false };
        Self {
            name: text.info.name.clone(),
            report: check::report(checked, text.info.revision, (list, false), &no_marks),
            is_known: locked(&host.scripting().texts).knows(&text.text),
            is_shipped: is_shipped(&text.text),
        }
    }

    /// The first error: a script with one does not start.
    pub fn error(&self) -> Option<&ScriptErrorOwned> {
        let is_error = |finding: &&FindingOwned| finding.severity == Severity::Error;
        self.report.findings.iter().find(is_error).map(|finding| &finding.error)
    }

    /// Whether it may drive a device: it calls a command of one that does more than read, or one the check cannot name.
    pub fn drives_a_device(&self) -> bool {
        let drives = |path: Option<&str>, effects: Effects| {
            !effects::is_harmless(path, effects) && path.is_none_or(|path| path.starts_with(DEVICES) || effects.contains(Effects::ACTUATE))
        };
        self.report
            .calls
            .iter()
            .any(|call| drives(call.path.as_ref().map(|path| path.as_str()), call.effects))
    }
}

impl Scripting {
    /// The name of `script` of `session` and whether its text was written or run on this PC, as of the last command, edit
    /// or opening there; `None` once it is gone.
    pub fn named(&self, session: SessionId, script: ScriptId) -> Option<(Name, bool)> {
        let mut texts = locked(&self.texts);
        let (store, known) = texts.read(session);
        let ScriptTextOwned { info, text } = store.get(script, known).ok()?;
        Some((info.name, known.holds(&text)))
    }
}

impl<H: ScriptHost> ScriptsArea<'_, H> {
    /// What the program `script` of the caller's session does.
    ///
    /// # Errors
    ///
    /// As `scripts.check`, and [ScriptsError::NotAProgram] for an analysis, a decoder or a look.
    pub async fn look(&self, cx: &CallContext, script: ScriptId) -> Reply<Look> {
        self.look_as(cx, script, ScriptUse::Program).await
    }

    /// What the script `script` of the caller's session does, which is to be used as `used_as`.
    ///
    /// # Errors
    ///
    /// As [Self::look]; [ScriptsError::NotAProgram] also for a program where another use is wanted.
    pub async fn look_as(&self, cx: &CallContext, script: ScriptId, used_as: ScriptUse) -> Reply<Look> {
        let (language, _) = self.language()?;
        let session = self.here(cx).await?;
        let Read { text, .. } = self.text(&session, script)?;
        if text.info.is_old {
            return Err(CallError::Api(ScriptsError::Old));
        }
        if text.info.used_as != used_as {
            return Err(CallError::Api(ScriptsError::NotAProgram));
        }
        let (_, checked) = self.checked(cx, &language, &text).await?;
        Ok(Look::of(&**self.host, &text, &checked))
    }

    /// Runs the program `script` of the caller's session as an entry of its timeline starts it.
    ///
    /// # Errors
    ///
    /// As `scripts.run`.
    pub async fn enter(&self, cx: &CallContext, script: ScriptId, entering: Entering<'_>) -> Reply<ScriptRunId> {
        let session = self.here(cx).await?;
        let revision = self.text(&session, script)?.text.info.revision;
        let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: entering.seen };
        self.launch(cx, spec, Some(entering)).await
    }

    /// Whether the setting says that the person is not asked about scripts written here.
    pub fn never_confirms(&self) -> bool {
        self.language().is_ok_and(|(_, settings)| settings.confirm == sw_settings::ConfirmScript::Never)
    }
}

/// A run whose process stands ready and has not called a command. Dropped without [Self::go] it ends, and nothing ran.
#[must_use = "it ends when it is dropped"]
pub struct Prepared {
    look: Look,
    actor: ActorId,
    go: LetGo,
}

impl fmt::Debug for Prepared {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Prepared")
            .field("name", &self.look.name)
            .field("actor", &self.actor)
            .finish_non_exhaustive()
    }
}

impl Prepared {
    pub(super) fn new((look, actor): (Look, ActorId), go: LetGo) -> Self {
        Self { look, actor, go }
    }

    /// What its script does, as it was read.
    pub const fn look(&self) -> &Look {
        &self.look
    }

    /// The actor its calls come from.
    pub const fn actor(&self) -> ActorId {
        self.actor
    }

    /// Lets it run.
    ///
    /// # Errors
    ///
    /// [ScriptsError::UnknownScript] and [ScriptsError::Changed] when the script is gone or another by now, and that the run
    /// ended while it stood ready.
    pub fn go(self) -> Reply<ScriptRunId> {
        (self.go)()
    }
}

impl<H: ScriptHost> ScriptsArea<'_, H> {
    /// Starts the process of the program `script` and compiles it there. It does nothing before [Prepared::go]. Whether it
    /// may run is not asked here: the caller does, now and once more before it lets it go.
    ///
    /// # Errors
    ///
    /// As [Self::look], and that no process is free.
    pub async fn prepare(&self, cx: &CallContext, script: ScriptId) -> Reply<Prepared> {
        let session = self.here(cx).await?;
        let revision = self.text(&session, script)?.text.info.revision;
        let spec = ScriptRunSpec { script, revision, on: ScriptRunOn::Session, seen: None };
        self.stand_ready(cx, spec).await
    }
}

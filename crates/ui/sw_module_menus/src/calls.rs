//! The calls of modules that the person chose in a menu of the window (DATA-26), from the click to what is said of them.
//!
//! Each goes through the gate as `data.call_module`, once, on a connection of its own that asks: where the gate asks the person,
//! the window shows [the one dialog](question). While a call runs it is among the jobs of the bottom bar, whose Cancel stops it.
//! What the module answers, or why it came to nothing, stands in a toast and in the messages of the bar. No call is sent a
//! second time, whatever became of it.

mod question;

pub use question::{CALL_IT, CALL_TITLE, DONT_CALL};

use crate::words::{label, title};
use core::time::Duration;
use egui::Context;
use sw_api::Caller;
use sw_api::sw_session_api::JobId;
use sw_commands::Commands;
use sw_data_api::{ModuleCallAnswerOwned, ModuleCallErrorOwned, NewModuleCallOwned, StepRefOwned};
use sw_panels::{Asking, Failed, notice};
use ve_basics::calls::im_promise::{Promise, Runtime};
use ve_dash::{Job, Jobs};
use ve_theme::Tone;
use wire_weaver::call::CallError;

use question::Questions;

/// The command that calls, as the gate knows it.
const CALLING: &str = "data.call_module";
/// How often a call is asked how far it is, and whether it asks something.
const ASK_AGAIN: Duration = Duration::from_millis(100);
/// Most calls of a window at once; the session's jobs have a limit of their own.
const CALLS_MAX: usize = 8;
/// What is said of a call that did what it was for, where its module says nothing.
const DONE: &str = "It is done.";
/// What is said of a call whose answer the app lost.
const NO_ANSWER: &str = "The app gave no answer: nobody knows how far the call got, and it is not sent again.";

/// What a call, or a look at it, answers: where it stands, or why it came to nothing.
type Answered = Result<ModuleCallAnswerOwned, String>;

/// What the window says of a call that ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CallSaid {
    /// How it went.
    pub tone: Tone,
    /// The entry with its module, and what is said of it.
    pub text: String,
}

/// The calls of one window that have not ended.
pub struct ModuleCalls {
    commands: Commands,
    runtime: Runtime,
    list: Vec<Calling>,
}

/// One call.
struct Calling {
    entry: StepRefOwned,
    /// The entry as the menu called it, and its module with the id.
    names: (String, String),
    /// The caller on whose connection it was made: the job is that caller's, and it leaves with this.
    asking: Asking,
    /// The call on its way, or the look at its job.
    asked: Option<Promise<Answered, Failed>>,
    /// Its job, once it runs as one, and the bar's.
    job: Option<(JobId, Job)>,
    questions: Questions,
    /// The cancel sent.
    stopping: Option<Promise<(), Failed>>,
    /// The egui time of the next look.
    again: f64,
}

impl ModuleCalls {
    /// The calls of the window of `commands`, their promises on `runtime`.
    pub const fn new(commands: Commands, runtime: Runtime) -> Self {
        Self { commands, runtime, list: Vec::new() }
    }

    /// Calls the module as `new` says, once. Whether the person is asked first is up to the gate.
    pub fn begin(&mut self, ctx: &Context, new: NewModuleCallOwned) {
        let names = self.names(&new.entry);
        if self.list.len() >= CALLS_MAX {
            return notice::raise(ctx, not_called(&names.0), format!("{CALLS_MAX} calls run already: wait for one to end"));
        }
        let asking = match self.commands.asking() {
            Ok(held) => Asking::on(held, self.runtime.clone()),
            Err(why) => return notice::raise(ctx, not_called(&names.0), format!("The question before it cannot be shown: {why}")),
        };
        let entry = new.entry.clone();
        let asked = sw_panels::spawn(asking.api(), CALLING, |api| sw_panels::answered(call(api, new)));
        self.list.push(Calling {
            entry,
            names,
            asking,
            asked: Some(asked),
            job: None,
            questions: Questions::default(),
            stopping: None,
            again: 0.0,
        });
        ctx.request_repaint();
    }

    /// The name of `entry` and that of its module with the id; the ids alone where it is not listed any more.
    fn names(&self, entry: &StepRefOwned) -> (String, String) {
        let all = self.commands.module_entries();
        let listed = all.iter().find(|one| one.told.entry == *entry);
        listed.map_or_else(
            || (sw_panels::shown_name(entry.id.as_str()), sw_panels::shown_name(entry.module.as_str())),
            |one| (label(one), title(one)),
        )
    }

    /// Follows the calls, those that run in `jobs`, with a toast for each that ended; what the window says of them. Never waits;
    /// call it once a frame.
    pub fn poll(&mut self, ctx: &Context, jobs: &Jobs) -> Vec<CallSaid> {
        let mut said = Vec::new();
        self.list.retain_mut(|calling| match calling.poll(ctx, jobs) {
            Some(answer) => {
                said.extend(calling.tell(ctx, answer));
                false
            }
            None => true,
        });
        if !self.list.is_empty() {
            ctx.request_repaint_after(ASK_AGAIN);
        }
        said
    }

    /// The dialog of the oldest call that asks the person. No other place makes a yes to a call of this window.
    pub fn dialog_ui(&mut self, ctx: &Context) {
        for calling in &mut self.list {
            if calling.questions.ui(ctx, (calling.asking.api(), &calling.names)) {
                break;
            }
        }
    }
}

impl Calling {
    /// Takes the answer that came and asks anew when that is due; what the call came to, once it ended.
    fn poll(&mut self, ctx: &Context, jobs: &Jobs) -> Option<Answered> {
        let now = ctx.input(|input| input.time);
        let is_due = now >= self.again;
        if is_due {
            self.again = now + ASK_AGAIN.as_secs_f64();
        }
        if self.job.is_none() {
            self.questions.poll(ctx, (self.asking.api(), &self.entry), is_due);
        }
        self.stop();
        if let Some(mut asked) = self.asked.take() {
            if asked.is_waiting() {
                self.asked = Some(asked);
                return None;
            }
            return match asked.take() {
                Some(Ok(Ok(ModuleCallAnswerOwned::Working { job, done }))) => {
                    self.works(jobs, (job, f32::from(done.get()) / 1_000.0));
                    None
                }
                Some(Ok(answer)) => Some(answer),
                Some(Err(failed)) => Some(Err(format!("{NO_ANSWER} ({failed})"))),
                None => Some(Err(NO_ANSWER.to_owned())),
            };
        }
        if let Some((job, _)) = self.job.as_ref().filter(|_| is_due) {
            let job = *job;
            self.asked = Some(sw_panels::spawn(self.asking.api(), "data.module_called", move |api| {
                sw_panels::answered(look(api, job))
            }));
        }
        None
    }

    /// Shows that it runs as `job`, `done` of it, 0 to 1.
    fn works(&mut self, jobs: &Jobs, (job, done): (JobId, f32)) {
        let (_, shown) = self.job.get_or_insert_with(|| (job, jobs.start(format!("{}: {}", self.names.0, self.names.1))));
        // a module that reports no progress has no end known
        if done > 0.0 {
            shown.set(done);
        }
    }

    /// Sends the cancel that the person asked for on the bar, once.
    fn stop(&mut self) {
        let Some((job, shown)) = &self.job else { return };
        if !shown.cancelled() || self.stopping.is_some() {
            return;
        }
        let job = *job;
        self.stopping = Some(sw_panels::spawn(self.asking.api(), "session.jobs.cancel", move |api| async move {
            Ok(api.session().jobs().cancel(&api.cx(), job).await?)
        }));
    }

    /// Raises the toast about the `answer` that ended it; what the window says of it, nothing where the person just said no.
    fn tell(&self, ctx: &Context, answer: Answered) -> Option<CallSaid> {
        let (entry, module) = &self.names;
        let (tone, text) = match answer {
            Ok(ModuleCallAnswerOwned::Done { says_done }) => {
                let said = sw_panels::shown(says_done.as_str());
                let said = if said.trim().is_empty() { DONE.to_owned() } else { said };
                notice::say(ctx, format!("{entry}: {module}"), said.clone());
                (Tone::Good, said)
            }
            Ok(_) => (Tone::Crit, NO_ANSWER.to_owned()),
            Err(_) if self.questions.is_refused() => return None,
            Err(why) => (Tone::Crit, why),
        };
        if tone == Tone::Crit {
            notice::raise(ctx, format!("{entry}: {module}"), text.clone());
        }
        Some(CallSaid { tone, text: format!("{entry}: {module}: {text}") })
    }
}

fn not_called(entry: &str) -> String {
    format!("Not called: {entry}")
}

/// Makes the call. It is spawned once, so nothing sends it again.
async fn call(api: Caller, new: NewModuleCallOwned) -> Answered {
    api.data().call_module(&api.cx(), new).await.map_err(|error| why(&error))
}

/// Asks what came of the call that runs as `job`.
async fn look(api: Caller, job: JobId) -> Answered {
    api.data().module_called(&api.cx(), job).await.map_err(|error| why(&error))
}

fn why(error: &CallError<ModuleCallErrorOwned>) -> String {
    sw_panels::shown(&error.to_string())
}

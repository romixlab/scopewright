//! The job of an export, followed to its end.

use crate::model::{self, TASK, taken};
use crate::window::Button;
use egui::{Context, Ui};
use sw_api::sw_session_api::{JobId, JobInfoOwned, JobStateOwned};
use sw_api_types::ww_si::Millis;
use sw_panels::{Api, Failed};
use ve_basics::calls::im_promise::Promise;
use ve_theme::loading::ProgressRing;
use ve_theme::{ActionButton, Answers};

/// Time between two looks at a running job.
const LOOK_EVERY: Millis<u64> = Millis::new(100);

/// A job followed to its end.
pub(crate) struct Running {
    job: JobId,
    /// The read of the job in flight.
    look: Option<Promise<JobInfoOwned, Failed>>,
    /// The egui time of the next read.
    next: f64,
    /// How much is written, 0 to 1.
    done: f32,
    /// The cancel sent.
    stopping: Option<Promise<(), Failed>>,
}

/// How a job ended.
pub(crate) enum Ended {
    Written,
    Stopped,
    Failed(String),
    /// The job could not be read, as when the window turned to another project: it goes on unseen.
    Lost(String),
}

impl Running {
    /// `job`, just started.
    pub(crate) const fn new(job: JobId) -> Self {
        Self { job, look: None, next: 0.0, done: 0.0, stopping: None }
    }

    /// Asks the job to stop.
    pub(crate) fn stop(&mut self, api: &Api) {
        let job = self.job;
        self.stopping = Some(sw_panels::spawn(api, TASK, move |caller| model::cancel(caller, job)));
    }

    /// Reads the job when that is due; how it ended, once it did.
    pub(crate) fn follow(&mut self, ctx: &Context, api: &Api) -> Option<Ended> {
        let now = ctx.input(|input| input.time);
        let every = std::time::Duration::from(LOOK_EVERY);
        ctx.request_repaint_after(every);
        // A refused cancel: the job goes on, and its button is on again.
        drop(taken(&mut self.stopping));
        let read = taken(&mut self.look);
        if read.is_none() && self.look.is_none() && now >= self.next {
            let job = self.job;
            self.next = now + every.as_secs_f64();
            self.look = Some(sw_panels::spawn(api, TASK, move |caller| model::job(caller, job)));
        }
        match read? {
            Ok(info) => {
                self.done = f32::from(info.done.get()) / 1000.0;
                match info.state {
                    JobStateOwned::Running => None,
                    JobStateOwned::Done => Some(Ended::Written),
                    JobStateOwned::Cancelled => Some(Ended::Stopped),
                    JobStateOwned::Failed { error } => Some(Ended::Failed(error.as_str().to_owned())),
                    JobStateOwned::Unknown(_) => Some(Ended::Failed("the job ended in a state this app does not know".to_owned())),
                }
            }
            Err(error) => Some(Ended::Lost(error.to_string())),
        }
    }

    /// Its progress, and what can be done while it runs.
    pub(crate) fn ui(&self, ui: &mut Ui, answers: &mut Answers<Button>) {
        ui.horizontal(|ui| {
            ui.add(ProgressRing::new(self.done).waiting_for("The file being written"));
            ui.label("Writing the file; it appears once it is whole.");
        });
        let sent = self.stopping.is_some().then_some("The cancel is sent");
        answers.button(
            ActionButton::new("Cancel export", "Stops it and leaves no file").disabled_because(sent),
            Button::Stop,
        );
        answers.button(
            ActionButton::new("In background", "Closes this window; a notice tells when it is done"),
            Button::Background,
        );
    }
}

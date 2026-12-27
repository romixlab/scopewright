//! The job of an export, followed to its end.

use crate::button::Button;
use crate::model::{self, TASK, taken};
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
    /// What it does now.
    phase: Phase,
    /// The phase as the job calls it.
    told: String,
    /// The cancel sent.
    stopping: Option<Promise<(), Failed>>,
}

/// What an export does, as far as the window tells it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    /// The format's program starts: nothing is written yet.
    Starting,
    /// The rows go into the file.
    Writing,
    /// The format works on after the last row.
    Finishing,
}

impl Phase {
    /// The phase the job calls `name`; any other is part of the writing.
    fn named(name: &str) -> Self {
        match name {
            "starting" => Self::Starting,
            "finishing" => Self::Finishing,
            _ => Self::Writing,
        }
    }

    /// What a person reads of it.
    const fn words(self) -> &'static str {
        match self {
            Self::Starting => "Starting the format's program; it may take up to 30 s.",
            Self::Writing => "Writing the file; it appears once it is whole.",
            Self::Finishing => "All rows are written; the format finishes the file.",
        }
    }
}

/// What the window says of a job while it runs.
pub(crate) struct Says {
    /// What the ring waits for.
    pub(crate) waits: &'static str,
    /// The button that stops it, and what that does.
    pub(crate) stop: (&'static str, &'static str),
    /// The button that closes the window over it, and what that does.
    pub(crate) background: (&'static str, &'static str),
}

/// What is said of the export of data.
const OF_DATA: Says = Says {
    waits: "The file being written",
    stop: ("Cancel export", "Stops it and leaves no file"),
    background: ("In background", "Closes this window; a notice tells when it is done"),
};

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
        Self {
            job,
            look: None,
            next: 0.0,
            done: 0.0,
            phase: Phase::Writing,
            told: String::new(),
            stopping: None,
        }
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
                self.phase = Phase::named(info.phase.as_str());
                info.phase.as_str().clone_into(&mut self.told);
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

    /// The phase as the job last called it; empty before the first look.
    pub(crate) fn told(&self) -> &str {
        &self.told
    }

    /// Its progress, and what can be done while it runs.
    pub(crate) fn ui(&self, ui: &mut Ui, answers: &mut Answers<Button>) {
        self.ui_as(ui, answers, self.phase.words(), &OF_DATA);
    }

    /// [Self::ui] with `now`, what it does now, and what `says` calls the rest.
    pub(crate) fn ui_as(&self, ui: &mut Ui, answers: &mut Answers<Button>, now: &str, says: &Says) {
        ui.horizontal(|ui| {
            ui.add(ProgressRing::new(self.done).waiting_for(says.waits));
            ui.label(now);
        });
        let sent = self.stopping.is_some().then_some("The cancel is sent");
        let (stop, about) = says.stop;
        answers.button(ActionButton::new(stop, about).disabled_because(sent), Button::Stop);
        let (background, about) = says.background;
        answers.button(ActionButton::new(background, about), Button::Background);
    }
}

#[cfg(test)]
mod tests {
    use super::Phase;

    #[test]
    fn a_program_that_starts_is_told_apart_from_the_writing() {
        assert_eq!(Phase::named("starting"), Phase::Starting);
        assert_eq!(Phase::named("finishing"), Phase::Finishing);
        for name in ["computing", "writing", "", "a phase of a later session"] {
            assert_eq!(Phase::named(name), Phase::Writing, "{name}");
        }
    }
}

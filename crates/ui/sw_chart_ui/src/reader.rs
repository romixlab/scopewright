//! Reads the tracks of a chart and computes it, off the UI's thread: again for another description, and on as its
//! recording grows.

use std::sync::Arc;
use std::time::Duration;
use sw_api_types::RunId;
use sw_capture::Captures;
use sw_chart_tracks::{Asked, Figure, Job, NoChart, Progress, Spec, chart_of_file};
use sw_commands::Commands;
use sw_panels::{Api, Failed};
use sw_timeline_ui::Growth;
use ve_basics::calls::im_promise::Promise;

/// The name of the computation on the session's pool.
const TASK: &str = "sw-chart";
/// How long a chart of a running recording stands before it is computed again, in seconds.
const REFRESH: f64 = 0.1;

/// Where a chart is computed: the runtime that waits, the pool, and the project its tracks are in.
pub(crate) struct Place<'a> {
    pub(crate) api: &'a Api,
    pub(crate) commands: &'a Commands,
    pub(crate) captures: &'a Captures,
}

/// Why there is no chart.
pub(crate) struct Problem {
    /// The reason, for a person.
    pub(crate) text: String,
    /// Whether it is no fault: nothing to draw yet, or the person stopped it.
    pub(crate) is_wait: bool,
}

/// What a computation came to: the job to go on with, and the chart.
struct Answer {
    job: Option<Job>,
    figure: Result<Figure, NoChart>,
}

/// A computation under way.
struct Computing {
    progress: Arc<Progress>,
    answer: Promise<Answer, Failed>,
}

/// Reads and computes the chart of a tile.
#[derive(Default)]
pub(crate) struct Reader {
    /// What was asked last, without what changes nothing in the chart.
    asked: Option<Spec>,
    job: Option<Job>,
    computing: Option<Computing>,
    figure: Option<Arc<Figure>>,
    problem: Option<Problem>,
    /// Items read for the chart so far.
    read: u64,
    /// Whether the person stopped it: it goes on when asked, not as the recording grows.
    is_stopped: bool,
    growth: Growth,
    is_live: bool,
    /// The time of the frame that began the last computation.
    begun: f64,
}

impl Drop for Reader {
    fn drop(&mut self) {
        if let Some(computing) = &self.computing {
            computing.progress.stop();
        }
    }
}

impl Reader {
    /// The chart computed last.
    pub(crate) fn figure(&self) -> Option<&Figure> {
        self.figure.as_deref()
    }

    /// [Self::figure], to keep beside the reader.
    pub(crate) fn shared(&self) -> Option<Arc<Figure>> {
        self.figure.clone()
    }

    /// Why there is none, or why it is not whole.
    pub(crate) fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
    }

    /// Whether a computation runs.
    pub(crate) fn is_computing(&self) -> bool {
        self.computing.is_some()
    }

    /// Whether the person stopped it.
    pub(crate) fn is_stopped(&self) -> bool {
        self.is_stopped
    }

    /// Whether its recording still runs.
    pub(crate) fn is_live(&self) -> bool {
        self.is_live
    }

    /// Items read so far.
    pub(crate) fn read(&self) -> u64 {
        self.read + self.computing.as_ref().map_or(0, |computing| computing.progress.read())
    }

    /// Stops the computation; what it read is kept.
    pub(crate) fn stop(&mut self) {
        if let Some(computing) = &self.computing {
            computing.progress.stop();
            self.is_stopped = true;
        }
    }

    /// Goes on after [Self::stop].
    pub(crate) fn again(&mut self) {
        self.is_stopped = false;
    }

    /// Forgets what it read, so that it is all read again.
    pub(crate) fn anew(&mut self) {
        (self.asked, self.job) = (None, None);
    }

    /// Follows `spec` and the recording: takes an answer that came and begins what is to be computed. Whether what it
    /// shows changed.
    pub(crate) fn follow(&mut self, ctx: &egui::Context, place: &Place<'_>, spec: &Spec) -> bool {
        let runs: Vec<RunId> = spec.from.iter().map(|from| from.track.run).collect();
        self.is_live = self.growth.follow(ctx, place.captures, &runs);
        let has_changed = self.poll();
        let wanted = drawn_part(spec);
        let is_other = self.asked.as_ref() != Some(&wanted);
        if let Some(computing) = &self.computing {
            if is_other {
                computing.progress.stop();
            }
            ctx.request_repaint();
            return has_changed;
        }
        if is_other {
            self.is_stopped = false;
        }
        if self.is_stopped || !(is_other || self.is_unfinished()) {
            return has_changed;
        }
        let now = ctx.input(|input| input.time);
        let rest = self.begun + REFRESH - now;
        if !is_other && self.figure.is_some() && rest > 0.0 {
            ctx.request_repaint_after(Duration::from_secs_f64(rest));
            return has_changed;
        }
        self.begun = now;
        self.begin(place, wanted);
        ctx.request_repaint();
        has_changed
    }

    /// Whether its tracks hold items it has not read. A run that does not read is told by its computation.
    fn is_unfinished(&self) -> bool {
        self.job.as_ref().is_some_and(|job| job.has_grown().unwrap_or(false))
    }

    fn begin(&mut self, place: &Place<'_>, spec: Spec) {
        let kept = self.job.take().and_then(|mut job| job.take(&spec).then_some(job));
        if kept.is_none() {
            self.read = 0;
        }
        let asked = Asked {
            captures: place.captures.clone(),
            spec: spec.clone(),
            describers: Arc::clone(place.commands.describers()),
            snapshots: place.commands.snapshots(),
        };
        let progress = Arc::new(Progress::default());
        let (commands, watched) = (place.commands.clone(), Arc::clone(&progress));
        let answer = sw_panels::spawn(place.api, TASK, move |_caller| async move {
            Ok(commands.blocking(TASK, move || compute(kept, asked, &watched)).await?)
        });
        self.computing = Some(Computing { progress, answer });
        self.asked = Some(spec);
    }

    /// Takes the answer once it came; whether one did.
    fn poll(&mut self) -> bool {
        let Some(mut computing) = self.computing.take() else { return false };
        if computing.answer.is_waiting() {
            self.computing = Some(computing);
            return false;
        }
        self.read += computing.progress.read();
        match computing.answer.take() {
            Some(Ok(Answer { job, figure })) => {
                self.job = job;
                self.show(figure);
            }
            Some(Err(failure)) => self.fail(format!("The chart could not be computed: {failure}"), false),
            None => {}
        }
        true
    }

    fn show(&mut self, figure: Result<Figure, NoChart>) {
        match figure {
            Ok(figure) => (self.figure, self.problem) = (Some(Arc::new(figure)), None),
            // stopped for another description, whose chart comes: the one shown stays until then
            Err(NoChart::Stopped) if !self.is_stopped => {}
            Err(NoChart::Stopped) => {
                let text = format!("Stopped after {} items. Compute goes on from there.", self.read);
                self.problem = Some(Problem { text, is_wait: true });
            }
            Err(NoChart::Empty) if self.is_live => self.fail("Nothing to draw yet: the chart comes with the first items.".to_owned(), true),
            Err(why @ NoChart::Empty) => self.fail(sentence(&why.to_string()), true),
            Err(why) => self.fail(sentence(&why.to_string()), false),
        }
    }

    fn fail(&mut self, text: String, is_wait: bool) {
        (self.figure, self.problem) = (None, Some(Problem { text, is_wait }));
    }
}

/// Runs `kept`, or the job of what is `asked`; a chart that is of a file has none.
fn compute(kept: Option<Job>, asked: Asked, progress: &Progress) -> Answer {
    if asked.spec.kind.is_of_file() {
        return Answer { job: None, figure: chart_of_file(&asked.spec) };
    }
    let mut job = match kept.map_or_else(|| Job::new(asked), Ok) {
        Ok(job) => job,
        Err(why) => return Answer { job: None, figure: Err(why) },
    };
    let figure = job.run(progress);
    Answer { job: Some(job), figure }
}

/// What of `spec` the chart depends on: its title and its link change nothing.
fn drawn_part(spec: &Spec) -> Spec {
    Spec { title: None, linked: true, ..spec.clone() }
}

/// `text` as a sentence: its first letter large, a full stop at its end.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    let first: String = chars.next().into_iter().flat_map(char::to_uppercase).collect();
    let stop = if text.ends_with('.') { "" } else { "." };
    format!("{first}{}{stop}", chars.as_str())
}

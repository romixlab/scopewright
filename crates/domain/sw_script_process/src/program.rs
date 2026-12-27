//! A run of a program: the app does what its process asks, through the run's own [Host], which checks the rights.

use crate::child::{Child, Ends, TICK, garbled, hangs};
use crate::convert::{Garbled, TooLarge, flat};
use crate::words::{cut, names, nanos, read_args, read_call, read_fault};
use std::path::Path;
use std::sync::Arc;
use sw_api_types::SessionTime;
use sw_link::script::{AnswerOwned, AskOwned, FromScriptOwned, PurposeOwned, ToScriptOwned};
use sw_script::{Fault, FaultKind, Go, Host, HostError, Limits, Names, Next, Steps, StreamId, Value};
use sw_script_api::TextPlace;

/// Runs `text` in a process of `program` for `host`, and waits for its end. What the system leaves `open` to it is printed
/// before the script does anything.
pub(crate) fn run((program, open): (Option<&Path>, Option<&str>), text: &str, host: &Arc<dyn Host>, limits: &Limits) -> Result<(), Fault> {
    let known = host.names();
    let purpose = PurposeOwned::Program { names: names(&known) };
    let waiting = Arc::clone(host);
    let child = Child::start(program, (text, limits, purpose), move || waiting.lost())?;
    if let Some(open) = open {
        host.print(open);
    }
    let mut run = Run {
        child,
        host: &**host,
        ends: Ends::default(),
        known,
        at: None,
        is_cleaning: false,
    };
    // a process that died was at the place it said last
    run.until_end().map_err(|fault| match fault.kind {
        FaultKind::Died => Fault { at: fault.at.or(run.at), ..fault },
        _ => fault,
    })
}

struct Run<'h> {
    child: Child,
    host: &'h dyn Host,
    ends: Ends,
    /// The commands the process knows.
    known: Arc<Names>,
    at: Option<TextPlace>,
    /// Whether its `on_end` runs.
    is_cleaning: bool,
}

/// What of an ask did not work.
enum NoAnswer {
    /// The script is told.
    Host(HostError),
    /// The process is ended.
    Garbled(Garbled),
}

impl From<HostError> for NoAnswer {
    fn from(error: HostError) -> Self {
        Self::Host(error)
    }
}

impl From<Garbled> for NoAnswer {
    fn from(error: Garbled) -> Self {
        Self::Garbled(error)
    }
}

impl From<TooLarge> for NoAnswer {
    fn from(error: TooLarge) -> Self {
        Self::Host(HostError::Failed(error.to_string()))
    }
}

impl Run<'_> {
    fn until_end(&mut self) -> Result<(), Fault> {
        loop {
            let steps = match self.child.hear(TICK)? {
                Some(FromScriptOwned::Ended { fault }) => return fault.map_or(Ok(()), |fault| Err(read_fault(fault))),
                Some(said) => self.take(said)?,
                None => Steps::new(0),
            };
            self.look(steps)?;
        }
    }

    /// Answers `ask`, which the script came to after `steps` more, at the place `at` of its text.
    fn asked(&mut self, at: Option<TextPlace>, steps: Steps, ask: AskOwned) -> Result<(), Fault> {
        if let Some(at) = at {
            self.at = Some(at);
            self.host.at(at);
        }
        self.look(steps)?;
        let answer = self.answer(ask)?;
        self.child.answer(answer)
    }

    /// Takes what it says before its end; gives the steps that are not counted yet.
    fn take(&mut self, said: FromScriptOwned) -> Result<Steps, Fault> {
        match said {
            FromScriptOwned::Ready => {}
            FromScriptOwned::Ask { at, steps, ask } => self.asked(at, steps, ask)?,
            FromScriptOwned::Steps { steps } => return Ok(steps),
            FromScriptOwned::Print { text } => self.host.print(&text),
            FromScriptOwned::Progress { progress } => self.host.progress(progress),
            FromScriptOwned::Close { stream } => self.host.close(StreamId(stream)),
            FromScriptOwned::Ending => {
                if !self.is_cleaning {
                    self.is_cleaning = true;
                    self.ends.cleans();
                    self.host.ending();
                }
            }
            _ => return Err(garbled("a program does not say that")),
        }
        Ok(Steps::new(0))
    }

    /// Counts `steps`, holds the script while the run is held, and ends it when the run is to end.
    fn look(&mut self, steps: Steps) -> Result<(), Fault> {
        let is_held = self.host.is_held();
        if is_held {
            self.child.say(&ToScriptOwned::Hold { is_held })?;
        }
        // waits while it is held
        let go = self.host.step(steps);
        if go == Go::End {
            self.ends.tell(&mut self.child, self.is_cleaning)?;
        }
        if is_held {
            self.child.say(&ToScriptOwned::Hold { is_held: false })?;
        }
        if !self.ends.is_late() {
            return Ok(());
        }
        // failed, not stopped: the person has to know that its cleaning up is not done
        let cleaning = if self.is_cleaning {
            "its on_end did not finish"
        } else {
            "its on_end did not run"
        };
        let hangs = hangs();
        Err(Fault { message: format!("{}; {cleaning}", hangs.message), ..hangs })
    }

    /// The answer to `ask`, for the script also when it did not work.
    fn answer(&mut self, ask: AskOwned) -> Result<AnswerOwned, Fault> {
        match self.done(ask) {
            Ok(answer) => Ok(answer),
            Err(NoAnswer::Host(HostError::Stopped)) => Ok(AnswerOwned::Stopped),
            Err(NoAnswer::Host(HostError::Failed(why))) => Ok(AnswerOwned::Failed { why: cut(&why) }),
            Err(NoAnswer::Garbled(why)) => Err(garbled(why)),
        }
    }

    /// The commands there are now, where they are others than the process knows.
    fn names_again(&mut self) -> AnswerOwned {
        let now = self.host.names_again();
        let is_known = Arc::ptr_eq(&now, &self.known) || now == self.known;
        let answer = (!is_known).then(|| names(&now));
        self.known = now;
        AnswerOwned::Names { names: answer }
    }

    // spirit-level: allow(function-complexity) one answer per kind of ask, a split would scatter them
    fn done(&mut self, ask: AskOwned) -> Result<AnswerOwned, NoAnswer> {
        Ok(match ask {
            AskOwned::Call { path, op } => {
                let value: Value = self.host.call(&read_call(path, op)?)?;
                AnswerOwned::Value { value: flat(&value)? }
            }
            AskOwned::Open { path, args } => {
                let stream = self.host.open(&path, &read_args(args)?)?.0;
                AnswerOwned::Opened { stream }
            }
            AskOwned::Next { stream, until } => next_answer(self.host.next(StreamId(stream), until.map(SessionTime::new))?)?,
            AskOwned::Now => AnswerOwned::Time { now: nanos(self.host.now()) },
            AskOwned::SleepUntil { until } => {
                self.host.sleep_until(SessionTime::new(until))?;
                AnswerOwned::Slept
            }
            AskOwned::Names => self.names_again(),
            AskOwned::Span | AskOwned::Summary { .. } | AskOwned::Crossings { .. } | AskOwned::Unknown(_) => {
                return Err(Garbled("a program does not ask that").into());
            }
        })
    }
}

/// What the script reads for what its stream gave.
fn next_answer(next: Next) -> Result<AnswerOwned, NoAnswer> {
    Ok(match next {
        Next::Item(item) => AnswerOwned::Item { item: Some(flat(&item)?) },
        Next::TimedOut => AnswerOwned::Item { item: None },
        Next::Ended => AnswerOwned::Ended,
    })
}

//! What a script reaches, on the side of its process: each call is a question to the app.

use crate::convert::value;
use crate::line::{Line, confused};
use crate::words::{args, cut, nanos, op, path, read_names, read_within, within};
use std::sync::{Arc, Mutex, PoisonError};
use sw_api_types::SessionTime;
use sw_link::script::{AnswerOwned, AskOwned, EDGES_MAX, FromScriptOwned, NamesOwned, PRINT_MAX};
use sw_script::analysis::Spend;
use sw_script::{Args, Call, Edge, Go, Host, HostError, Names, Next, Samples, Stats, Steps, StreamId, Value};
use sw_script_api::{RunProgress, TextPlace};
use ww_si::Count;

/// The [Host] of a program.
pub(crate) struct RemoteHost {
    line: Arc<Line>,
    names: Mutex<Arc<Names>>,
}

impl RemoteHost {
    pub(crate) fn new(line: Arc<Line>, names: NamesOwned) -> Self {
        Self { line, names: Mutex::new(Arc::new(read_names(names))) }
    }
}

fn failed(error: &impl ToString) -> HostError {
    HostError::Failed(error.to_string())
}

impl Host for RemoteHost {
    fn names(&self) -> Arc<Names> {
        self.names.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    fn names_again(&self) -> Arc<Names> {
        // a name stays unknown when they cannot be read
        if let Ok(AnswerOwned::Names { names: Some(names) }) = self.line.ask(AskOwned::Names) {
            *self.names.lock().unwrap_or_else(PoisonError::into_inner) = Arc::new(read_names(names));
        }
        self.names()
    }

    fn call(&self, call: &Call) -> Result<Value, HostError> {
        let path = path(&call.path).map_err(HostError::Failed)?;
        let op = op(&call.op).map_err(|error| failed(&error))?;
        match self.line.ask(AskOwned::Call { path, op })? {
            AnswerOwned::Value { value: given } => value(given).map_err(|error| failed(&error)),
            _ => Err(confused()),
        }
    }

    fn open(&self, at: &str, given: &Args) -> Result<StreamId, HostError> {
        let path = path(at).map_err(HostError::Failed)?;
        let args = args(given).map_err(|error| failed(&error))?;
        match self.line.ask(AskOwned::Open { path, args })? {
            AnswerOwned::Opened { stream } => Ok(StreamId(stream)),
            _ => Err(confused()),
        }
    }

    fn next(&self, stream: StreamId, until: Option<SessionTime>) -> Result<Next, HostError> {
        match self.line.ask(AskOwned::Next { stream: stream.0, until: until.map(nanos) })? {
            AnswerOwned::Item { item: Some(item) } => value(item).map(Next::Item).map_err(|error| failed(&error)),
            AnswerOwned::Item { item: None } => Ok(Next::TimedOut),
            AnswerOwned::Ended => Ok(Next::Ended),
            _ => Err(confused()),
        }
    }

    fn close(&self, stream: StreamId) {
        self.line.say(&FromScriptOwned::Close { stream: stream.0 });
    }

    fn now(&self) -> SessionTime {
        match self.line.ask(AskOwned::Now) {
            Ok(AnswerOwned::Time { now }) => SessionTime::new(now),
            // the app is gone, or the run was stopped: the script ends at its next step
            _ => SessionTime::default(),
        }
    }

    fn sleep_until(&self, at: SessionTime) -> Result<(), HostError> {
        match self.line.ask(AskOwned::SleepUntil { until: nanos(at) })? {
            AnswerOwned::Slept => Ok(()),
            _ => Err(confused()),
        }
    }

    fn print(&self, text: &str) {
        self.line.say(&FromScriptOwned::Print { text: cut::<PRINT_MAX>(text) });
    }

    fn progress(&self, progress: RunProgress) {
        self.line.say(&FromScriptOwned::Progress { progress });
    }

    fn at(&self, place: TextPlace) {
        self.line.at(place);
    }

    fn step(&self, steps: Steps) -> Go {
        self.line.count(steps);
        self.line.flags.go()
    }

    fn ending(&self) {
        self.line.flags.ending();
        self.line.say(&FromScriptOwned::Ending);
    }
}

/// The [Samples] of an analysis.
pub(crate) struct RemoteSamples {
    pub(crate) line: Arc<Line>,
    pub(crate) unit: String,
}

impl RemoteSamples {
    /// The answer to `ask`; `None` when the app gives none, and then the script ends: the app counts what is read, and
    /// answers no more once that is too much.
    fn read(&self, ask: AskOwned, spend: Spend<'_>) -> Option<AnswerOwned> {
        let answer = self.line.ask(ask).ok();
        if answer.is_none() {
            // what it gives says that the script ends, which the caller sees by itself
            let _ends: bool = spend(Steps::new(u64::MAX));
        }
        answer
    }
}

impl Samples for RemoteSamples {
    fn span(&self) -> Option<(SessionTime, SessionTime)> {
        match self.line.ask(AskOwned::Span) {
            Ok(AnswerOwned::Span { span }) => span.map(read_within),
            _ => None,
        }
    }

    fn unit(&self) -> &str {
        &self.unit
    }

    fn stats(&self, from: SessionTime, to: SessionTime, spend: Spend<'_>) -> Option<Stats> {
        match self.read(AskOwned::Summary { within: within((from, to)) }, spend)? {
            AnswerOwned::Summary { summary } => summary.map(|summary| Stats {
                min: summary.min,
                max: summary.max,
                mean: summary.mean,
                count: summary.count,
                deviation: summary.deviation,
            }),
            _ => None,
        }
    }

    fn edges(&self, span: (SessionTime, SessionTime), level: f64, max: usize, spend: Spend<'_>) -> Vec<Edge> {
        let most = Count::new(u32::try_from(max.min(EDGES_MAX)).unwrap_or(u32::MAX));
        let ask = AskOwned::Crossings { within: within(span), level, most };
        match self.read(ask, spend) {
            Some(AnswerOwned::Crossings { crossings }) => {
                let edge = |crossing: &sw_link::script::Crossing| Edge { at: SessionTime::new(crossing.at), rising: crossing.is_rising };
                crossings.iter().map(edge).collect()
            }
            _ => Vec::new(),
        }
    }
}

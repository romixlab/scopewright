//! An allowed program as a module of steps, of readers, of pipelines or of calls, as the app's own ones are used.

use crate::start::{Host, Running, StartFailed, Wanted, not_started};
use crate::work::Offers;
use crate::{Work, told};
use eventfull_module_host::{Ended, Grants, ModuleFile};
use eventfull_pipeline_client::PipelineProgram;
use eventfull_reader_api::{self as reader, ReaderModule, ReaderModuleDyn};
use eventfull_step_api::{self as step, StepModule, StepModuleDyn};
use eventfull_table_api::{BlockOwned, JobErrorOwned, JobId};
use eventfull_table_client::{ReaderProgram, StepProgram};
use futures_lite::future::or;
use std::sync::Arc;
use sw_modules::{CallModule, CallRun, InUse, Listed, StartError, StartedBy, StartedPipeline, Stopping};
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error, ErrorKind};

/// What a call says that was given up.
const STOPPED: &str = "it was stopped";

/// A program the person allowed for steps, readers, pipelines or calls.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Usable {
    pub(crate) file: ModuleFile,
    pub(crate) grants: Grants,
    /// Whether it can open connections with them.
    pub(crate) has_network: bool,
    pub(crate) offers: Offers,
}

impl Usable {
    /// Adds it to `modules`, each start of it by `host`.
    pub(crate) fn add_to(&self, modules: &mut InUse, host: &Arc<Host>) {
        let shape = self.file.shape.clone();
        let (host, file, known) = (Arc::clone(host), self.file.clone(), self.grants.clone());
        match &self.offers {
            Offers::Formats => {}
            Offers::Readers(readers) => {
                let start = move |by: StartedBy, stopping: Stopping| -> Result<Box<dyn ReaderModuleDyn>, StartError> {
                    let wanted = Wanted { file: &file, known: &known, work: Work::Read };
                    let program = host.start(wanted, (by, stopping), ReaderProgram::start);
                    let program = program.map_err(|e| failed(&file, e))?;
                    Ok(Box::new(Served { program, label: file.shape.label.clone() }))
                };
                let listed = Listed::program_for(shape, readers.clone(), start).with_network(self.has_network);
                modules.readers.push(listed);
            }
            Offers::Steps(steps) => {
                let start = move |by: StartedBy, stopping: Stopping| -> Result<Box<dyn StepModuleDyn>, StartError> {
                    let wanted = Wanted { file: &file, known: &known, work: Work::Step };
                    let program = host.start(wanted, (by, stopping), StepProgram::start);
                    let program = program.map_err(|e| failed(&file, e))?;
                    Ok(Box::new(Served { program, label: file.shape.label.clone() }))
                };
                let listed = Listed::program_for(shape, steps.clone(), start).with_network(self.has_network);
                modules.steps.push(listed);
            }
            Offers::Pipelines(pipelines) => {
                let start = move |by: StartedBy, stopping: Stopping| -> Result<Box<StartedPipeline>, StartError> {
                    let wanted = Wanted { file: &file, known: &known, work: Work::Pipeline };
                    let running = host.start(wanted, (by, stopping), PipelineProgram::start);
                    let (program, held, stopped) = running.map_err(|e| failed(&file, e))?.split();
                    Ok(Box::new(StartedPipeline { program, held: Box::new(held), stopped }))
                };
                let listed = Listed::program_for(shape, pipelines.clone(), start).with_network(self.has_network);
                modules.pipelines.push(listed);
            }
            Offers::Calls => {
                let make = {
                    let file = file.clone();
                    move |run: CallRun<'_>| host.call(Wanted { file: &file, known: &known, work: Work::Call }, run)
                };
                modules.calls.push(CallModule::program(file, self.has_network, make));
            }
        }
    }
}

/// Why the program of `file` did not start, in one sentence with its causes; its own words in it stand in quotation marks.
pub(crate) fn failed(file: &ModuleFile, error: StartFailed) -> StartError {
    match error {
        StartFailed::Stopped => "it was stopped while its program started".into(),
        StartFailed::Failed(cause) => not_started(&file.shape.label, &*cause).into(),
    }
}

/// A started program that serves one piece of work. A call of it is given up once that is to stop.
struct Served<P> {
    program: Running<P>,
    label: String,
}

type Answer<T> = Result<T, CallError<JobErrorOwned>>;

impl<P> Served<P> {
    /// What `call` answers. Where the program ended instead, the error says so of the program by name, with its last words.
    async fn until_stopped<T, E: From<Error>>(
        &self,
        call: impl Future<Output = Result<T, E>>,
        into_error: impl FnOnce(E) -> Result<E, Error>,
    ) -> Result<T, E> {
        let stop = async {
            self.program.stopped().await;
            Err(E::from(Error::new(ErrorKind::Cancelled, STOPPED)))
        };
        match or(call, stop).await {
            Ok(answer) => Ok(answer),
            Err(error) => Err(into_error(error).unwrap_or_else(|error| E::from(self.named(error)))),
        }
    }

    /// The answer of a call that may answer with an error of the contract.
    async fn asked<T>(&self, call: impl Future<Output = Answer<T>>) -> Answer<T> {
        self.until_stopped(call, |error| error.into_api().map(CallError::Api)).await
    }

    /// `error`, where it is of a program that ended, with the name of the program.
    fn named(&self, error: Error) -> Error {
        let Some(ended) = error.cause().and_then(|cause| cause.downcast_ref::<Ended>()) else {
            return error;
        };
        Error::new(error.kind(), told(&self.label, &ended.to_string(), &ended.said))
    }
}

impl StepModule for Served<StepProgram> {
    type Module<'a> = <StepProgram as StepModule>::Module<'a>;

    fn module(&self) -> Self::Module<'_> {
        StepModule::module(self.program.program())
    }

    async fn check(&self, cx: &CallContext, request: step::RequestOwned) -> Answer<step::PlanOwned> {
        self.asked(StepModule::check(self.program.program(), cx, request)).await
    }

    async fn begin(&self, cx: &CallContext, request: step::RequestOwned) -> Answer<JobId> {
        self.asked(StepModule::begin(self.program.program(), cx, request)).await
    }

    async fn write(&self, cx: &CallContext, job: JobId, block: BlockOwned) -> Answer<step::StepOwned> {
        self.asked(StepModule::write(self.program.program(), cx, job, block)).await
    }

    async fn finish(&self, cx: &CallContext, job: JobId) -> Answer<step::StepOwned> {
        self.asked(StepModule::finish(self.program.program(), cx, job)).await
    }

    async fn take(&self, cx: &CallContext, job: JobId) -> Answer<step::StepOwned> {
        self.asked(StepModule::take(self.program.program(), cx, job)).await
    }

    async fn cancel(&self, cx: &CallContext, job: JobId) -> Result<(), Error> {
        self.until_stopped(StepModule::cancel(self.program.program(), cx, job), Err).await
    }
}

impl ReaderModule for Served<ReaderProgram> {
    type Module<'a> = <ReaderProgram as ReaderModule>::Module<'a>;
    type Feed<'a> = <ReaderProgram as ReaderModule>::Feed<'a>;

    fn module(&self) -> Self::Module<'_> {
        ReaderModule::module(self.program.program())
    }

    fn feed(&self) -> Self::Feed<'_> {
        ReaderModule::feed(self.program.program())
    }

    async fn recognise(&self, cx: &CallContext, head: reader::FileHeadOwned) -> Answer<reader::RecognisedOwned> {
        self.asked(ReaderModule::recognise(self.program.program(), cx, head)).await
    }

    async fn begin(&self, cx: &CallContext, request: reader::RequestOwned) -> Answer<JobId> {
        self.asked(ReaderModule::begin(self.program.program(), cx, request)).await
    }

    async fn take(&self, cx: &CallContext, job: JobId) -> Answer<reader::StepOwned> {
        self.asked(ReaderModule::take(self.program.program(), cx, job)).await
    }

    async fn give(&self, cx: &CallContext, job: JobId, bytes: Vec<u8>) -> Answer<reader::StepOwned> {
        self.asked(ReaderModule::give(self.program.program(), cx, job, bytes)).await
    }

    async fn read(&self, cx: &CallContext, job: JobId, wanted: reader::WantedOwned) -> Answer<reader::StepOwned> {
        self.asked(ReaderModule::read(self.program.program(), cx, job, wanted)).await
    }

    async fn cancel(&self, cx: &CallContext, job: JobId) -> Result<(), Error> {
        self.until_stopped(ReaderModule::cancel(self.program.program(), cx, job), Err).await
    }
}

//! Any module of readers behind the link of the worker's program, for those that misbehave: the program itself serves only
//! modules made with the kit.

use eventfull_feed_api::NoFeed;
use eventfull_reader_api::{CONTRACT, FileHeadOwned, ReaderModule, ReaderModuleDyn, RecognisedOwned, RequestOwned, StepOwned, WantedOwned};
use eventfull_table_api::{JobErrorOwned, JobId};
use futures_lite::future::block_on;
use std::io::{PipeReader, PipeWriter};
use std::sync::Arc;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};

type Called<T> = Result<T, CallError<JobErrorOwned>>;
type Shared = Arc<dyn ReaderModuleDyn>;

/// Passes each call on, and has no feed.
pub struct PassedOn(Shared);

eventfull_module::serve! {
    contract: eventfull_reader_api :: ReaderModuleApi,
    terms: eventfull_reader_api::CONTRACT,
    local: "eventfull_reader_api::ReaderModule",
    id: eventfull_reader_api::READER_MODULE_API_FULL_GID,
    wire: eventfull_reader_api::READER_MODULE_API_WIRE_VERSION,
    module: crate::served::PassedOn,
}

/// Serves `module` as the worker's program does, until the app is gone.
pub(crate) fn serve_module(module: Shared, hears: PipeReader, says: PipeWriter) {
    let shape = block_on(ReaderModule::module(&module).shape(&CallContext::local())).expect("it describes itself");
    let (link, make) = served::parts(PassedOn(module));
    // the app ends a link that it does not like, and says why
    eventfull_module::serve_over(&shape, &CONTRACT, link, make, hears, says, || Ok(())).ok();
}

impl ReaderModule for PassedOn {
    type Module<'a> = <Shared as ReaderModule>::Module<'a>;
    type Feed<'a> = NoFeed;

    fn module(&self) -> Self::Module<'_> {
        ReaderModule::module(&self.0)
    }

    fn feed(&self) -> NoFeed {
        NoFeed::default()
    }

    async fn recognise(&self, cx: &CallContext, head: FileHeadOwned) -> Called<RecognisedOwned> {
        ReaderModule::recognise(&self.0, cx, head).await
    }

    async fn begin(&self, cx: &CallContext, request: RequestOwned) -> Called<JobId> {
        ReaderModule::begin(&self.0, cx, request).await
    }

    async fn take(&self, cx: &CallContext, job: JobId) -> Called<StepOwned> {
        ReaderModule::take(&self.0, cx, job).await
    }

    async fn give(&self, cx: &CallContext, job: JobId, bytes: Vec<u8>) -> Called<StepOwned> {
        ReaderModule::give(&self.0, cx, job, bytes).await
    }

    async fn read(&self, cx: &CallContext, job: JobId, wanted: WantedOwned) -> Called<StepOwned> {
        ReaderModule::read(&self.0, cx, job, wanted).await
    }

    async fn cancel(&self, cx: &CallContext, job: JobId) -> Result<(), Error> {
        ReaderModule::cancel(&self.0, cx, job).await
    }
}

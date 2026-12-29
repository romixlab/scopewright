//! The recordings of a file taken in on a thread that has other work, such as the one of a page (DATA-15).

use super::error::ImportError;
use super::file::{Asked, FileBytes, file_info};
use super::importer::Importer;
use super::job::Progress;
use super::module_error::{ModuleFault, module_error, run_error};
use super::recordings::{NoRows, Recorded, Told, Writes, all_recordings, due, link_to};
use core::cell::Cell;
use core::ops::ControlFlow;
use core::time::Duration;
use eventfull_reader_api::{RecordingSink, RequestOwned, RestOwned};
use eventfull_table_host::{Opening, TURN};
use std::sync::Arc;
use sw_import_csv::RowCount;
use sw_modules::ReaderModule;
use wire_weaver::CallContext;
use ww_si::Bytes;

impl Importer {
    /// [Self::read_recordings] by readers in place, in short turns: after about 4 ms by the clock `now` it is pending, and the
    /// next poll goes on. Whoever polls it lets the page draw in between.
    ///
    /// # Errors
    ///
    /// As [Self::read_recordings].
    pub async fn read_recordings_in_turns<S: RecordingSink>(
        &self,
        in_use: &[ReaderModule],
        file: &mut dyn FileBytes,
        recorded: Recorded<'_>,
        sink: &mut S,
        (go, now): (&dyn Fn(Progress) -> ControlFlow<()>, impl Fn() -> Duration + Send + Sync + 'static),
    ) -> Result<RestOwned, ImportError> {
        let (listed, info) = due(in_use, file, recorded)?;
        let (given, of) = (Cell::new(Bytes::new(0)), file.size());
        let told = || go(Progress { read: given.get().min(of), of, rows: RowCount::new(0) });
        let readers = self.open_own(listed, &told)?;
        let cx = CallContext::local();
        let request = RequestOwned {
            reader: recorded.read_as.reader.reader.clone(),
            file: file_info(file),
            settings: recorded.read_as.settings.clone(),
        };
        let link = link_to(&readers);
        let mut asked = Asked { file, given: &given };
        let mut sink = Told::new(sink, Arc::new(Writes::default()));
        let read = async {
            let opening = Opening::new(&*readers, &cx, info, request).await?;
            let mut opening = opening.in_turns(now, TURN).feed_link(&link);
            let found = opening.found(&mut asked, &|_| told()).await?;
            if found != recorded.looked.found {
                opening.stop().await;
                return Ok(None);
            }
            let reading = opening.read(all_recordings(&found)).await?;
            reading.run(&mut asked, &mut NoRows, &mut sink, &|_| told()).await.map(Some)
        };
        let rest = read.await.map_err(|error| run_error(listed, error))?;
        let rest = rest.ok_or_else(|| module_error(listed, ModuleFault::OtherParts))?;
        asked.file.unchanged().map_err(ImportError::Source)?;
        Ok(rest)
    }
}

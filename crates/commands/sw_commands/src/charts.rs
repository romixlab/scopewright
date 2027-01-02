//! What the `charts` area of [sw_charts] needs of the process (AI-43).

use crate::process::Process;
use std::sync::Arc;
use sw_capture::eventfull_store::Store;
#[cfg(not(target_arch = "wasm32"))]
use sw_charts::NamedFile;
use sw_layout_commands::layouts::LayoutsArea;
use sw_layouts_api::Layouts;
use sw_session_host::at_once::AtOnce;
use sw_session_host::host::Tasks;

/// The process, as the `charts` area sees it.
#[derive(Clone)]
pub struct ChartsHost(pub(crate) Arc<Process>);

impl sw_charts::ChartHost for ChartsHost {
    fn tasks(&self) -> &dyn Tasks {
        &*self.0.tasks
    }

    fn charts(&self) -> &AtOnce {
        &self.0.charts
    }

    #[cfg(not(target_arch = "wasm32"))]
    fn file(
        &self,
        cx: &wire_weaver::CallContext,
        access: sw_actors::Access,
        NamedFile { path, extension, arg }: NamedFile<'_>,
    ) -> crate::project::Reply<std::path::PathBuf> {
        let folders = sw_session_host::lock::locked(&self.0.folders).clone();
        let folders = folders.ok_or_else(|| wire_weaver::call::Error::unavailable("no folder for charts"))?;
        // a chart keeps the whole path of its file: a caller kept to the projects folder reaches it by its name in there
        let within = match access {
            sw_actors::Access::Read => name_within(&folders.projects(), path),
            sw_actors::Access::Write => None,
        };
        let named = crate::project::Named { path: within.as_deref().unwrap_or(path), extension, arg };
        let file = crate::project::file_named(&folders, &self.0.actors, (cx, access), named)?;
        // a person's relative path begins there as an agent's does
        let file = folders.projects().join(file);
        if access == sw_actors::Access::Write {
            return Ok(file);
        }
        let refused = wire_weaver::call::CallError::Api(sw_session_api::SessionError::PathRefused);
        crate::far_reads::given(&self.0, cx, path, file).ok_or(refused)
    }

    fn board(&self) -> &sw_chart_board::Board {
        &self.0.chart_board
    }

    fn table_board(&self) -> &sw_chart_board::Board<sw_chart_board::TableSpec> {
        &self.0.table_board
    }

    fn store(&self, cx: &wire_weaver::CallContext) -> Result<Arc<Store>, wire_weaver::call::Error> {
        Ok(Arc::clone(self.0.session(cx)?.tapes().captures().store()))
    }

    fn layouts(&self) -> impl Layouts + Send + Sync {
        LayoutsArea::new(&self.0)
    }
}

/// The name in `folder` of the file at the whole path `path`; `None` for one that is not written as lying there.
#[cfg(not(target_arch = "wasm32"))]
fn name_within(folder: &std::path::Path, path: &str) -> Option<String> {
    let real = folder.canonicalize().ok()?;
    let path = std::path::Path::new(path);
    let name = path.strip_prefix(folder).or_else(|_| path.strip_prefix(real)).ok()?;
    name.to_str().map(str::to_owned)
}

//! `session.project`: the caller's session saved, moved to disk or closed, and where its data lies (PLAT-8).

use super::Reply;
use crate::page_files;
use crate::process::Process;
#[cfg(target_arch = "wasm32")]
use crate::project;
use std::sync::Arc;
use sw_scripts::ScriptsArea;
use sw_session_api::{
    ChangeKind, DiskLeftOwned, FreedOwned, OffListId, OffTimelineOwned, ProjectPathOwned, SESSION_NAME_MAX, StorageOwned,
};
use wire_weaver::CallContext;
#[cfg(target_arch = "wasm32")]
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;
use ww_si::Count;
use ww_si::units::Byte;

/// The `project` level of `session`, as [Commands](crate::Commands) serves it.
pub struct ProjectLevel<'a> {
    process: &'a Arc<Process>,
}

impl<'a> ProjectLevel<'a> {
    pub(super) fn new(process: &'a Arc<Process>) -> Self {
        Self { process }
    }
}

impl sw_session_api::project::Project for ProjectLevel<'_> {
    async fn save(&self, cx: &CallContext) -> Reply<()> {
        ScriptsArea::new(self.process).save_drafts(cx).await?;
        if let Some(files) = page_files::of(self.process) {
            return page_files::save(self.process, cx, &*files, None).await;
        }
        #[cfg(not(target_arch = "wasm32"))]
        return {
            let of = self.process.fixed(cx)?;
            let layout = sw_layout_commands::layouts::project_layout(&**self.process, of.1.id).await;
            crate::saving::save(&of, cx, (None, layout)).await
        };
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn save_as(&self, cx: &CallContext, path: ProjectPathOwned) -> Reply<()> {
        ScriptsArea::new(self.process).save_drafts(cx).await?;
        if let Some(files) = page_files::of(self.process) {
            return page_files::save(self.process, cx, &*files, Some(&path.0)).await;
        }
        #[cfg(not(target_arch = "wasm32"))]
        return {
            let of = self.process.fixed(cx)?;
            let layout = sw_layout_commands::layouts::project_layout(&**self.process, of.1.id).await;
            crate::saving::save(&of, cx, (Some(&path.0), layout))
                .await
                .inspect(|()| self.process.note(ChangeKind::Sessions))
        };
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn rename(&self, cx: &CallContext, name: MaxLen<String, SESSION_NAME_MAX>) -> Reply<()> {
        crate::renaming::rename(self.process, cx, name.as_str())
            .await
            .inspect(|()| self.process.note(ChangeKind::Sessions))
    }

    async fn suggest_path(&self, cx: &CallContext) -> Reply<ProjectPathOwned> {
        if page_files::of(self.process).is_some() {
            return page_files::suggest_path(self.process, cx);
        }
        #[cfg(not(target_arch = "wasm32"))]
        return crate::suggest::path(self.process, cx);
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn spill(&self, cx: &CallContext) -> Reply<()> {
        crate::memory::spill(&self.process.session(cx)?, sw_session_api::SpillWhy::Asked).await.map(|_| ())
    }

    async fn close(&self, cx: &CallContext) -> Reply<()> {
        crate::opening::close(self.process, cx, false).await
    }

    async fn discard_and_close(&self, cx: &CallContext) -> Reply<()> {
        crate::opening::close(self.process, cx, true).await
    }

    async fn storage(&self, cx: &CallContext) -> Reply<StorageOwned> {
        Ok(self.process.session(cx)?.storage())
    }

    async fn give_up_unwritten(&self, cx: &CallContext, seen: Count<Byte, u64>) -> Reply<Count<Byte, u64>> {
        crate::finishing::give_up(&*self.process.session(cx)?, seen).await
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn disk_left(&self, cx: &CallContext) -> Reply<DiskLeftOwned> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::disk_left::left(&*self.process.session(cx)?).await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn off_timeline(&self, cx: &CallContext) -> Reply<OffTimelineOwned> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::freeing::found(&self.process.session(cx)?).await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn delete_off_timeline(&self, cx: &CallContext, seen: OffListId) -> Reply<FreedOwned> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::freeing::delete(&self.process.fixed(cx)?, cx, seen).await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }
}

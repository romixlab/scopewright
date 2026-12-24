//! `session.project`: the caller's session saved, moved to disk or closed, and where its data lies (PLAT-8).

use super::Reply;
use crate::process::Process;
#[cfg(target_arch = "wasm32")]
use crate::project;
use std::sync::Arc;
#[cfg(not(target_arch = "wasm32"))]
use sw_session_api::ChangeKind;
use sw_session_api::{DiskLeftOwned, ProjectPathOwned, SESSION_NAME_MAX, StorageOwned};
use wire_weaver::CallContext;
#[cfg(target_arch = "wasm32")]
use wire_weaver::call::Error;
use ww_api::prelude::MaxLen;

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
    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn save(&self, cx: &CallContext) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return {
            let session = self.process.session(cx);
            let layout = crate::layouts::project_layout(self.process, session.id).await;
            crate::saving::save(&session, cx, (None, layout)).await
        };
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn save_as(&self, cx: &CallContext, path: ProjectPathOwned) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return {
            let session = self.process.session(cx);
            let layout = crate::layouts::project_layout(self.process, session.id).await;
            crate::saving::save(&session, cx, (Some(&path.0), layout))
                .await
                .inspect(|()| self.process.note(ChangeKind::Sessions))
        };
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn rename(&self, cx: &CallContext, name: MaxLen<String, SESSION_NAME_MAX>) -> Reply<()> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::renaming::rename(self.process, cx, name.as_str())
            .await
            .inspect(|()| self.process.note(ChangeKind::Sessions));
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn suggest_path(&self, cx: &CallContext) -> Reply<ProjectPathOwned> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::suggest::path(self.process, &self.process.session(cx));
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }

    async fn spill(&self, cx: &CallContext) -> Reply<()> {
        crate::memory::spill(&self.process.session(cx), sw_session_api::SpillWhy::Asked).await.map(|_| ())
    }

    async fn close(&self, cx: &CallContext) -> Reply<()> {
        crate::opening::close(self.process, cx, false)
    }

    async fn discard_and_close(&self, cx: &CallContext) -> Reply<()> {
        crate::opening::close(self.process, cx, true)
    }

    async fn storage(&self, cx: &CallContext) -> Reply<StorageOwned> {
        Ok(self.process.session(cx).storage())
    }

    #[cfg_attr(target_arch = "wasm32", expect(unused_variables, reason = "the browser keeps no project files"))]
    async fn disk_left(&self, cx: &CallContext) -> Reply<DiskLeftOwned> {
        #[cfg(not(target_arch = "wasm32"))]
        return crate::disk::left(&self.process.session(cx)).await;
        #[cfg(target_arch = "wasm32")]
        return Err(Error::unavailable(project::NO_FILES).into());
    }
}

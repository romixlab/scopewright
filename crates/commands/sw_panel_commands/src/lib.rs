//! `panels`: the panel files of a project for agents and scripts (DEV-41).
//!
//! [PanelsArea] serves the area of [sw_panels_api] over a [PanelHost]. The files are read in `files`, the devices a panel
//! names are found in `seats`, and `open` has what each part shows now. `check` tells what the parts find, and `acts` sets
//! and calls.
//!
//! Nothing here writes to a device by itself: a write is a command of the caller, sent through the gate of the host.

mod acts;
mod check;
mod files;
mod open;
mod seats;

use crate::open::Open;
use std::sync::Arc;
use sw_actors::clipped;
use sw_api::sw_layouts_api::{Layouts as _, OpenedWidgetOwned};
use sw_api::{Caller, ScopewrightDyn};
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned, WidgetSourceOwned};
use sw_capture::eventfull_store::Store;
use sw_panel_files::allow::whole;
use sw_panel_files::file::{ENDING, FOLDER, WIDGET};
use sw_panel_files::{PanelOwned, setting};
use sw_panels_api::{
    PANEL_ID_MAX, PANEL_NAME_MAX, PANEL_ROLES_MAX, PANEL_VALUE_MAX, PanelCheckOwned, PanelDoneOwned, PanelErrorOwned, PanelListOwned,
    PanelPermission, PanelRoleOwned, PanelShownOwned, PanelTextOwned,
};
use sw_session_host::host::{Tasks, blocking};
use sw_settings::Settings;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// What a call of the area answers.
pub(crate) type Reply<T> = Result<T, CallError<PanelErrorOwned>>;
/// The name of a panel.
type Name = MaxLen<String, PANEL_NAME_MAX>;
/// The id of a part.
type PartId = MaxLen<String, PANEL_ID_MAX>;
/// Which devices the caller chose.
type Roles = Option<MaxLen<Vec<PanelRoleOwned>, PANEL_ROLES_MAX>>;

/// The name of the work on panel files, run through [Tasks::blocking].
const TASK: &str = "sw-panels";

/// What the area needs of the app that serves it, for the caller of a context.
pub trait PanelHost: Send + Sync {
    /// The files of the caller's project, and what runs a read of them.
    ///
    /// # Errors
    ///
    /// The caller has no session.
    fn files(&self, cx: &CallContext) -> Result<(Arc<Store>, Arc<dyn Tasks>), Error>;

    /// The settings in use in the caller's project.
    ///
    /// # Errors
    ///
    /// The caller has no session.
    fn settings(&self, cx: &CallContext) -> Result<Arc<Settings>, Error>;

    /// Whether the person allowed `part` in the caller's project on this PC.
    ///
    /// # Errors
    ///
    /// The caller has no session.
    fn has_allowed(&self, cx: &CallContext, part: &str) -> Result<bool, Error>;

    /// The command API behind its gate.
    fn served(&self) -> Arc<dyn ScopewrightDyn>;
}

/// The `panels` area over the app `H`.
pub struct PanelsArea<'a, H> {
    host: &'a H,
}

impl<'a, H: PanelHost> PanelsArea<'a, H> {
    /// The area as `host` serves it.
    pub fn new(host: &'a H) -> Self {
        Self { host }
    }

    /// The command API as the caller of `cx` reaches it: the gate judges each call as that caller's.
    fn caller(&self, cx: &CallContext) -> Caller {
        Caller::in_context(self.host.served(), *cx)
    }

    /// Runs `work` on the files of the caller's project, off this thread.
    async fn off<T: Send + 'static>(&self, cx: &CallContext, work: impl FnOnce(&Store) -> T + Send + 'static) -> Reply<T> {
        let (store, tasks) = self.host.files(cx)?;
        Ok(blocking(&*tasks, TASK, move || work(&store)).await?)
    }

    /// The panel `name`.
    async fn panel(&self, cx: &CallContext, name: Name) -> Reply<PanelOwned> {
        self.off(cx, move |store| files::panel(store, name.as_str())).await?.map_err(CallError::Api)
    }

    /// `panel` with the devices it stands for, before any value is read.
    async fn opened(&self, cx: &CallContext, panel: PanelOwned, roles: Roles) -> Reply<Open> {
        let settings = setting::by_key(&*self.host.settings(cx)?);
        let roles = roles.map(MaxLen::into_inner).unwrap_or_default();
        Open::new(&self.caller(cx), panel, settings, &roles).await
    }
}

impl<H: PanelHost> sw_panels_api::Panels for PanelsArea<'_, H> {
    async fn list(&self, cx: &CallContext) -> Reply<PanelListOwned> {
        let (mut list, wanted) = self.off(cx, files::list).await?;
        for (entry, wanted) in list.panels.iter_mut().zip(wanted) {
            if wanted.is_empty() {
                continue;
            }
            let is_allowed = self.host.has_allowed(cx, &whole(entry.name.as_str(), &wanted))?;
            entry.permission = if is_allowed {
                PanelPermission::Allowed
            } else {
                PanelPermission::NotAllowed
            };
        }
        Ok(list)
    }

    async fn check(&self, cx: &CallContext, panel: PanelTextOwned, devices: Roles) -> Reply<PanelCheckOwned> {
        let bytes = match panel {
            PanelTextOwned::File(name) => {
                let read = self.off(cx, move |store| files::bytes(store, name.as_str())).await?;
                read.map_err(CallError::Api)?
            }
            PanelTextOwned::Text(text) => text.into_inner().into_bytes(),
            PanelTextOwned::Unknown(_) => return Err(Error::unimplemented("a panel is named, or given as its text").into()),
        };
        match sw_panel_files::faults::read_all(&bytes) {
            Ok(panel) => {
                let lines = core::str::from_utf8(&bytes).map(sw_panel_files::faults::lines).unwrap_or_default();
                Ok(check::told(&self.opened(cx, panel, devices).await?, &lines))
            }
            Err(faults) => Ok(check::faulty(&faults)),
        }
    }

    async fn open(&self, cx: &CallContext, name: Name) -> Reply<OpenedWidgetOwned> {
        let path = files::path(name.as_str());
        // a file with faults opens: its tile tells them
        let found = self.off(cx, move |store| files::bytes(store, name.as_str()).map(drop)).await?;
        found.map_err(CallError::Api)?;
        let source = WidgetSourceOwned::Data(DataRefOwned {
            place: DataPlaceOwned::Project,
            path: DataPathOwned(short(&path)),
        });
        let caller = self.caller(cx);
        let opened = caller.layouts().open_widget(&caller.cx(), short(WIDGET), Some(source), None, None, None).await;
        opened.map_err(|error| error.map_api(|why| PanelErrorOwned::NotDone { why: short(&why.to_string()) }))
    }

    async fn read(&self, cx: &CallContext, name: Name, devices: Roles) -> Reply<PanelShownOwned> {
        let panel = self.panel(cx, name).await?;
        let mut open = self.opened(cx, panel, devices).await?;
        open.read_all().await;
        Ok(open.told())
    }

    async fn set(
        &self,
        cx: &CallContext,
        name: Name,
        part: PartId,
        value: MaxLen<String, PANEL_VALUE_MAX>,
        devices: Roles,
    ) -> Reply<PanelDoneOwned> {
        let panel = self.panel(cx, name).await?;
        let mut open = self.opened(cx, panel, devices).await?;
        acts::set(&self.caller(cx), &mut open, part.as_str(), value.as_str().trim()).await
    }

    async fn press(&self, cx: &CallContext, name: Name, part: PartId, devices: Roles) -> Reply<PanelDoneOwned> {
        let panel = self.panel(cx, name).await?;
        let mut open = self.opened(cx, panel, devices).await?;
        acts::press(&mut open, part.as_str()).await
    }
}

/// `text` as an answer holds it, cut where it is longer than `N` bytes.
pub(crate) fn short<const N: usize>(text: &str) -> MaxLen<String, N> {
    MaxLen::new(clipped(text, N)).expect("clipped to its most")
}

/// The first `N` of `items`.
pub(crate) fn first<T, const N: usize>(items: impl IntoIterator<Item = T>) -> MaxLen<Vec<T>, N> {
    MaxLen::new(items.into_iter().take(N).collect::<Vec<T>>()).expect("no more were taken")
}

const _: () = assert!(
    FOLDER.len() + PANEL_NAME_MAX + ENDING.len() <= sw_api_types::DATA_PATH_MAX,
    "the path of a panel is never cut"
);

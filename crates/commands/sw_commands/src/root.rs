//! The root of the command API: its areas, and the devices mounted under their roles.

use crate::actors::ActorsArea;
use crate::areas::AreasArea;
use crate::capture::CaptureArea;
use crate::commands::Commands;
use crate::reports::ReportsArea;
use crate::session::SessionArea;
use crate::share::ShareArea;
use crate::slot_acts;
use crate::updates::UpdatesArea;
use crate::view::ViewArea;
use sw_layout_commands::layouts::LayoutsArea;
use sw_library::LibraryArea;
use sw_pictures::PictureArea;
use sw_recording::firmware::FirmwareArea;
use sw_recording::hub::HubArea;
use sw_scripts::ScriptsArea;
use wire_weaver::call::{Error, ItemStream};
use wire_weaver::slot::SlotView;
use wire_weaver::ww_api::mount::MountNameOwned;
use wire_weaver::{CallContext, ValidIndicesOwned};
use ww_keyed::KeyEvent;

impl sw_api::Scopewright for Commands {
    type Session<'a> = SessionArea<'a>;
    type Capture<'a> = CaptureArea<'a>;
    type Hub<'a> = HubArea<'a, crate::process::Process>;
    type View<'a> = ViewArea<'a>;
    type Layouts<'a> = LayoutsArea<'a, crate::process::Process>;
    type Library<'a> = LibraryArea<'a, crate::process::Process>;
    type Actors<'a> = ActorsArea<'a>;
    type Updates<'a> = UpdatesArea<'a>;
    type Scripts<'a> = ScriptsArea<'a, crate::process::Process>;
    type Picture<'a> = PictureArea<'a, crate::process::Process>;
    type Areas<'a> = AreasArea<'a>;
    type Reports<'a> = ReportsArea<'a>;
    type Data<'a> = sw_data_commands::DataArea<'a, crate::process::Process>;
    type Charts<'a> = sw_charts::ChartsArea<crate::charts::ChartsHost>;
    type Firmware<'a> = FirmwareArea<'a, Self>;

    fn session(&self) -> SessionArea<'_> {
        SessionArea::new(&self.process)
    }

    fn capture(&self) -> CaptureArea<'_> {
        CaptureArea::new(&self.process)
    }

    fn hub(&self) -> HubArea<'_, crate::process::Process> {
        HubArea::new(&self.process)
    }

    fn view(&self) -> ViewArea<'_> {
        ViewArea::new(&self.process)
    }

    fn layouts(&self) -> LayoutsArea<'_, crate::process::Process> {
        LayoutsArea::new(&self.process)
    }

    fn library(&self) -> LibraryArea<'_, crate::process::Process> {
        LibraryArea::new(&self.process)
    }

    fn actors(&self) -> ActorsArea<'_> {
        ActorsArea::new(&self.process)
    }

    fn updates(&self) -> UpdatesArea<'_> {
        UpdatesArea::new(&self.process)
    }

    fn scripts(&self) -> ScriptsArea<'_, crate::process::Process> {
        ScriptsArea::new(&self.process)
    }

    fn picture(&self) -> PictureArea<'_, crate::process::Process> {
        PictureArea::new(&self.process)
    }

    fn areas(&self) -> AreasArea<'_> {
        AreasArea::new(self)
    }

    fn reports(&self) -> ReportsArea<'_> {
        ReportsArea::new(&self.process)
    }

    fn data(&self) -> Self::Data<'_> {
        sw_data_commands::DataArea::new(&self.process)
    }

    type Net<'a> = crate::net::NetArea<'a>;
    fn net(&self) -> Self::Net<'_> {
        crate::net::NetArea::new(&self.process)
    }

    type Traffic<'a> = crate::traffic::TrafficArea<'a>;
    fn traffic(&self) -> Self::Traffic<'_> {
        crate::traffic::TrafficArea::new(&self.process)
    }

    type Camera<'a> = crate::camera::CameraArea<'a>;
    fn camera(&self) -> Self::Camera<'_> {
        crate::camera::CameraArea::new(&self.process)
    }

    type Poses<'a> = sw_pose_commands::PosesArea<'a, crate::process::Process>;
    fn poses(&self) -> Self::Poses<'_> {
        sw_pose_commands::PosesArea::new(&self.process)
    }

    type Share<'a> = ShareArea<'a>;
    fn share(&self) -> ShareArea<'_> {
        ShareArea::new(&self.process)
    }

    type Panels<'a> = sw_panel_commands::PanelsArea<'a, Self>;
    fn panels(&self) -> Self::Panels<'_> {
        sw_panel_commands::PanelsArea::new(self)
    }

    fn charts(&self) -> Self::Charts<'_> {
        sw_charts::ChartsArea::new(crate::charts::ChartsHost(std::sync::Arc::clone(&self.process)))
    }

    fn firmware(&self) -> FirmwareArea<'_, Self> {
        FirmwareArea::new(self)
    }

    async fn devices(&self, _cx: &CallContext, index: u32) -> Result<SlotView<'_>, Error> {
        let cell = self.process.devices.slot(index)?;
        Ok(SlotView::new(slot_acts::around(&self.process, index, cell)))
    }

    async fn devices_valid_indices(&self, _cx: &CallContext) -> Result<ValidIndicesOwned, Error> {
        Ok(self.process.devices.valid_indices())
    }

    async fn devices_index_of(&self, _cx: &CallContext, key: MountNameOwned) -> Result<Option<u32>, Error> {
        Ok(self.process.devices.index_of(&key.0))
    }

    async fn devices_key(&self, _cx: &CallContext, index: u32) -> Result<MountNameOwned, Error> {
        self.process.devices.key(index)
    }

    async fn devices_keys(&self, _cx: &CallContext) -> Result<ItemStream<KeyEvent<u32, MountNameOwned>>, Error> {
        Ok(self.process.devices.keys())
    }
}

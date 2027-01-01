//! What a window's start page is about: the devices connected, and the way to the view of one.

use eframe::egui;
use sw_devices_ui::{ConnectedDevice, ConnectedDevices};
use sw_timeline_ui::StartDevice;

/// The connected devices of a window, told to its start page.
pub(crate) struct Starts {
    devices: ConnectedDevices,
    connected: Vec<ConnectedDevice>,
}

impl Starts {
    /// Those of the session `api` calls.
    pub(crate) fn new(api: sw_panels::Api) -> Self {
        Self { devices: ConnectedDevices::new(api), connected: Vec::new() }
    }

    /// Tells the start page of `ctx` which devices are connected; why a view asked for did not open.
    pub(crate) fn poll(&mut self, ctx: &egui::Context) -> Vec<String> {
        if let Some(connected) = self.devices.poll(ctx) {
            let name = |device: &ConnectedDevice| StartDevice {
                role: device.role.0.as_str().to_owned(),
                product: device.product.clone(),
            };
            sw_timeline_ui::give_start_devices(ctx, connected.iter().map(name).collect());
            self.connected = connected;
        }
        self.devices.failed()
    }

    /// Whether the device the hub lists under `key` is connected, as last read.
    pub(crate) fn is_connected(&self, key: &str) -> bool {
        self.connected.iter().any(|device| device.key == key)
    }

    /// Brings the view of the first connected device to the front; why not, when it cannot.
    pub(crate) fn open_device(&mut self) -> Result<(), String> {
        let first = self.connected.first().ok_or("No device is connected any more")?;
        let role = first.role.clone();
        self.devices.show_view(role).map_err(|full| format!("The device's view did not open: {full}"))
    }
}

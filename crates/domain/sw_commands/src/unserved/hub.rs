//! `hub`, every command refused as not served yet.

use super::Unserved;
use wire_weaver::CallContext;
use wire_weaver::call::Error;

impl sw_devices_api::Hub for Unserved {
    async fn devices(
        &self,
        _cx: &CallContext,
    ) -> Result<
        wire_weaver::shrink_wrap::MaxLen<Vec<sw_devices_api::DeviceInfoOwned>, 64>,
        wire_weaver::call::CallError<sw_devices_api::HubError>,
    > {
        Err(Error::unimplemented("hub.devices").into())
    }

    async fn roles(
        &self,
        _cx: &CallContext,
    ) -> Result<
        wire_weaver::shrink_wrap::MaxLen<Vec<sw_api_types::RoleBindingOwned>, 32>,
        wire_weaver::call::CallError<sw_devices_api::HubError>,
    > {
        Err(Error::unimplemented("hub.roles").into())
    }

    async fn bind(
        &self,
        _cx: &CallContext,
        _role: sw_api_types::RoleOwned,
        _device: sw_api_types::DeviceKeyOwned,
    ) -> Result<(), wire_weaver::call::CallError<sw_devices_api::HubError>> {
        Err(Error::unimplemented("hub.bind").into())
    }

    async fn pin(
        &self,
        _cx: &CallContext,
        _role: sw_api_types::RoleOwned,
        _pinned: bool,
    ) -> Result<(), wire_weaver::call::CallError<sw_devices_api::HubError>> {
        Err(Error::unimplemented("hub.pin").into())
    }

    async fn label(
        &self,
        _cx: &CallContext,
        _device: sw_api_types::DeviceKeyOwned,
        _text: Option<wire_weaver::shrink_wrap::MaxLen<String, 64>>,
    ) -> Result<(), wire_weaver::call::CallError<sw_devices_api::HubError>> {
        Err(Error::unimplemented("hub.label").into())
    }

    async fn connect(
        &self,
        _cx: &CallContext,
        _role: sw_api_types::RoleOwned,
    ) -> Result<(), wire_weaver::call::CallError<sw_devices_api::HubError>> {
        Err(Error::unimplemented("hub.connect").into())
    }

    async fn disconnect(
        &self,
        _cx: &CallContext,
        _role: sw_api_types::RoleOwned,
    ) -> Result<(), wire_weaver::call::CallError<sw_devices_api::HubError>> {
        Err(Error::unimplemented("hub.disconnect").into())
    }

    async fn identify(
        &self,
        _cx: &CallContext,
        _role: sw_api_types::RoleOwned,
    ) -> Result<(), wire_weaver::call::CallError<sw_devices_api::HubError>> {
        Err(Error::unimplemented("hub.identify").into())
    }
}

//! `layouts`, every command refused as not served yet.

use super::Unserved;
use wire_weaver::CallContext;
use wire_weaver::call::Error;

impl sw_layouts_api::Layouts for Unserved {
    async fn list(
        &self,
        _cx: &CallContext,
    ) -> Result<
        wire_weaver::shrink_wrap::MaxLen<Vec<sw_layouts_api::LayoutInfoOwned>, 128>,
        wire_weaver::call::CallError<sw_layouts_api::LayoutError>,
    > {
        Err(Error::unimplemented("layouts.list").into())
    }

    async fn current(
        &self,
        _cx: &CallContext,
    ) -> Result<sw_layouts_api::LayoutInfoOwned, wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.current").into())
    }

    async fn load(
        &self,
        _cx: &CallContext,
        _name: wire_weaver::shrink_wrap::MaxLen<String, 64>,
    ) -> Result<(), wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.load").into())
    }

    // spirit-level: allow(near-duplicate-fns) one command each of the generated trait, alike while unserved
    async fn save(
        &self,
        _cx: &CallContext,
        _name: wire_weaver::shrink_wrap::MaxLen<String, 64>,
    ) -> Result<(), wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.save").into())
    }

    // spirit-level: allow(near-duplicate-fns) one command each of the generated trait, alike while unserved
    async fn replace(
        &self,
        _cx: &CallContext,
        _name: wire_weaver::shrink_wrap::MaxLen<String, 64>,
    ) -> Result<(), wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.replace").into())
    }

    async fn rename(
        &self,
        _cx: &CallContext,
        _name: wire_weaver::shrink_wrap::MaxLen<String, 64>,
        _to: wire_weaver::shrink_wrap::MaxLen<String, 64>,
    ) -> Result<(), wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.rename").into())
    }

    // spirit-level: allow(near-duplicate-fns) one command each of the generated trait, alike while unserved
    async fn delete(
        &self,
        _cx: &CallContext,
        _name: wire_weaver::shrink_wrap::MaxLen<String, 64>,
    ) -> Result<(), wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.delete").into())
    }

    // spirit-level: allow(near-duplicate-fns) one command each of the generated trait, alike while unserved
    async fn export(
        &self,
        _cx: &CallContext,
        _name: wire_weaver::shrink_wrap::MaxLen<String, 64>,
        _path: wire_weaver::shrink_wrap::MaxLen<String, 1024>,
    ) -> Result<(), wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.export").into())
    }

    async fn import(
        &self,
        _cx: &CallContext,
        _path: wire_weaver::shrink_wrap::MaxLen<String, 1024>,
    ) -> Result<sw_layouts_api::LayoutInfoOwned, wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.import").into())
    }

    async fn open_widget(
        &self,
        _cx: &CallContext,
        _kind: wire_weaver::shrink_wrap::MaxLen<String, 32>,
        _source: Option<sw_api_types::SourceRefOwned>,
    ) -> Result<sw_api_types::WidgetRefOwned, wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.open_widget").into())
    }

    async fn close_widget(
        &self,
        _cx: &CallContext,
        _widget: sw_api_types::WidgetRefOwned,
    ) -> Result<(), wire_weaver::call::CallError<sw_layouts_api::LayoutError>> {
        Err(Error::unimplemented("layouts.close_widget").into())
    }
}

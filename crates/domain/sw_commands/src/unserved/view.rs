//! `view`, every command refused as not served yet.

use super::Unserved;
use sw_api_types::eventfull_core;
use wire_weaver::CallContext;
use wire_weaver::call::Error;

impl sw_view_api::View for Unserved {
    async fn get(&self, _cx: &CallContext) -> Result<sw_api_types::ViewStateOwned, wire_weaver::call::CallError<sw_view_api::ViewError>> {
        Err(Error::unimplemented("view.get").into())
    }

    async fn select(
        &self,
        _cx: &CallContext,
        _selection: sw_api_types::SelectionOwned,
    ) -> Result<(), wire_weaver::call::CallError<sw_view_api::ViewError>> {
        Err(Error::unimplemented("view.select").into())
    }

    async fn set_cursor(
        &self,
        _cx: &CallContext,
        _cursor: sw_api_types::CursorId,
        _at: Option<sw_api_types::SessionTime>,
    ) -> Result<(), wire_weaver::call::CallError<sw_view_api::ViewError>> {
        Err(Error::unimplemented("view.set_cursor").into())
    }

    async fn show(
        &self,
        _cx: &CallContext,
        _range: sw_api_types::TimeRange,
        _tracks: Option<wire_weaver::shrink_wrap::MaxLen<Vec<sw_api_types::TrackRef>, 64>>,
    ) -> Result<(), wire_weaver::call::CallError<sw_view_api::ViewError>> {
        Err(Error::unimplemented("view.show").into())
    }

    async fn mark(
        &self,
        _cx: &CallContext,
        _target: sw_api_types::TargetOwned,
        _name: wire_weaver::shrink_wrap::MaxLen<String, 64>,
        _kind: sw_view_api::MarkerKind,
    ) -> Result<eventfull_core::EntryRef, wire_weaver::call::CallError<sw_view_api::ViewError>> {
        Err(Error::unimplemented("view.mark").into())
    }

    async fn point(
        &self,
        _cx: &CallContext,
        _target: Option<sw_api_types::TargetOwned>,
        _note: Option<wire_weaver::shrink_wrap::MaxLen<String, 128>>,
    ) -> Result<(), wire_weaver::call::CallError<sw_view_api::ViewError>> {
        Err(Error::unimplemented("view.point").into())
    }

    async fn presence(
        &self,
        _cx: &CallContext,
    ) -> Result<Result<((), wire_weaver::call::ItemStream<sw_view_api::PresenceOwned>), sw_view_api::ViewError>, Error> {
        Err(Error::unimplemented("view.presence").into())
    }
}

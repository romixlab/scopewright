//! What a layout holds, as the commands say it and back: its name, widgets, channels and roles, and why one was refused.

use super::{Name, Reply};
use sw_api_types::{
    DataPathOwned, DataPlaceOwned, DataRefOwned, DataRoot, LimitError, RoleOwned, RunId, SeriesChannel, SourceRefOwned, TrackId, TrackPair,
    TrackRef, WidgetRefOwned, WidgetSourceOwned,
};
use sw_devices::{RolesError, Wanted};
use sw_layouts::{Channel, Current, Kept, LayoutName, LayoutsError, NamedRole, Source, Widget};
use sw_layouts_api::{LayoutError, LayoutInfoOwned};
use sw_session_host::calls::invalid;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::MaxLen;

/// `name`, argument `arg` of the call, as a layout name.
pub(super) fn layout_name(name: &Name, arg: u8) -> Reply<LayoutName> {
    LayoutName::new(name).map_err(|e| invalid(arg, &e.to_string()))
}

/// The layout `name` as the commands show it, beside `current`.
pub(super) fn info(name: &str, is_current: bool, current: &Current) -> LayoutInfoOwned {
    LayoutInfoOwned {
        name: MaxLen::new(name.to_owned()).expect("a layout name fits"),
        current: is_current,
        unsaved: is_current && current.unsaved(),
    }
}

/// `source`, argument `arg` of the call, as a layout keeps it.
pub(super) fn source_of(source: WidgetSourceOwned, arg: u8) -> Reply<Source> {
    Ok(match source {
        WidgetSourceOwned::Device(source) => Source::Device { role: source.role.0.into_inner(), path: source.path.into_inner() },
        WidgetSourceOwned::Track(TrackRef { run, track }) => Source::Track { record: run.record, nonce: run.nonce, track: track.0 },
        WidgetSourceOwned::Pair(TrackPair { x, y }) => Source::Pair { x: kept_channel(x), y: kept_channel(y) },
        WidgetSourceOwned::Data(data) => {
            if DataRoot::split(data.path.0.as_str()).is_none() {
                return Err(invalid(arg, "a path of data is files/, data/, scripts/ or settings/, then a name"));
            }
            let kept = match data.place {
                DataPlaceOwned::Project => Kept::Project,
                DataPlaceOwned::Pc => Kept::Pc,
                DataPlaceOwned::Attached(name) => Kept::Attached(name.into_inner()),
                DataPlaceOwned::Unknown(_) => return Err(invalid(arg, "a place of a later version")),
            };
            Source::Data { kept, data: data.path.0.into_inner() }
        }
        WidgetSourceOwned::Unknown(_) => return Err(invalid(arg, "a widget's source of a later version")),
    })
}

/// `source` of a layout as the commands show it; `None` for a role or path a layout file made too long.
fn widget_source(source: &Source) -> Option<WidgetSourceOwned> {
    Some(match source {
        Source::Device { role, path } => WidgetSourceOwned::Device(SourceRefOwned {
            role: RoleOwned(MaxLen::new(role.clone()).ok()?),
            path: MaxLen::new(path.clone()).ok()?,
        }),
        Source::Track { record, nonce, track } => WidgetSourceOwned::Track(TrackRef {
            run: RunId { record: *record, nonce: *nonce },
            track: TrackId(*track),
        }),
        Source::Pair { x, y } => WidgetSourceOwned::Pair(TrackPair { x: series_channel(*x), y: series_channel(*y) }),
        Source::Data { kept, data } => WidgetSourceOwned::Data(DataRefOwned {
            place: match kept {
                Kept::Project => DataPlaceOwned::Project,
                Kept::Pc => DataPlaceOwned::Pc,
                Kept::Attached(name) => DataPlaceOwned::Attached(MaxLen::new(name.clone()).ok()?),
            },
            path: DataPathOwned(MaxLen::new(data.clone()).ok()?),
        }),
    })
}

/// `c` as a layout keeps it.
const fn kept_channel(c: SeriesChannel) -> Channel {
    Channel {
        record: c.run.record,
        nonce: c.run.nonce,
        track: c.track.0,
        channel: c.channel,
    }
}

/// `c` of a layout as the commands show it.
pub(super) const fn series_channel(c: Channel) -> SeriesChannel {
    SeriesChannel {
        run: RunId { record: c.record, nonce: c.nonce },
        track: TrackId(c.track),
        channel: c.channel,
    }
}

/// `widget` of a layout as the commands show it; `None` for one whose kind, role or path a layout file made too long.
pub(crate) fn widget_ref(widget: &Widget) -> Option<WidgetRefOwned> {
    let source = match &widget.source {
        Some(source) => Some(widget_source(source)?),
        None => None,
    };
    Some(WidgetRefOwned {
        kind: MaxLen::new(widget.kind.clone()).ok()?,
        source,
        instance: widget.instance,
    })
}

/// `role` of the session as a layout keeps it.
pub(crate) fn named_role(role: Wanted) -> NamedRole {
    NamedRole { role: role.role, product: role.product, pin: role.pin }
}

/// `role` of a layout as the session takes it.
pub(crate) fn wanted(role: &NamedRole) -> Wanted {
    Wanted {
        role: role.role.clone(),
        product: role.product.clone(),
        pin: role.pin.clone(),
    }
}

/// Why the roles of a layout were not taken.
pub(super) fn roles_error(e: RolesError) -> CallError<LayoutError> {
    match e {
        RolesError::TooMany { max } => limit(max),
        RolesError::BadRole => CallError::Api(LayoutError::NotALayout),
        RolesError::UnknownRole | RolesError::Unbound | RolesError::WrongProduct => Error::internal(e.to_string()).into(),
    }
}

/// [LayoutError::Limit] of `max`.
fn limit(max: usize) -> CallError<LayoutError> {
    let max = u32::try_from(max).expect("a small limit fits u32");
    CallError::Api(LayoutError::Limit { limit: LimitError::TooMany { max } })
}

/// `e` as the commands answer it; a bad name is argument `arg` of the call.
pub(super) fn api(e: LayoutsError, arg: u8) -> CallError<LayoutError> {
    let error = match e {
        LayoutsError::Name(e) => return invalid(arg, &e.to_string()),
        LayoutsError::Unknown => LayoutError::UnknownLayout,
        LayoutsError::Exists => LayoutError::Exists,
        LayoutsError::TooMany { max } => return limit(max),
        LayoutsError::UnknownKind => LayoutError::UnknownWidgetKind,
        LayoutsError::UnknownWidget => LayoutError::UnknownWidget,
        LayoutsError::Io(_) => LayoutError::Io,
        LayoutsError::Format(_) => LayoutError::NotALayout,
    };
    CallError::Api(error)
}

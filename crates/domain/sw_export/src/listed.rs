//! A module as the command lists it.

use crate::first::{bounded, first};
use eventfull_export_host::api::FormatInfoOwned;
use eventfull_module_api::{PermissionKindOwned, PermissionOwned, SettingsGroupOwned, ShapeOwned};
use eventfull_module_host::{Grants, Standing};
use sw_session_api::{ExportGroupOwned, ExportModuleInfoOwned, ExportModuleState, ExportPermissionKind, ExportPermissionOwned};
use ww_api::prelude::MaxLen;

/// Why a program the person never allowed is not used.
const NOT_ALLOWED: &str = "New, not started: you allow it in the Settings window, page Export programs.";
/// Why a program that changed is not used.
const CHANGED: &str = "Its files are not those you allowed. It is not started until you allow them in the Settings window.";
/// Why a program that lacks a permission is not used.
const LACKING: &str = "It cannot work without a permission you took back. The Settings window grants it again.";

/// How a module is listed.
pub(crate) struct Entry<'a> {
    program: &'a str,
    pub(crate) state: ExportModuleState,
    pub(crate) why: Option<String>,
    grants: Grants,
}

impl<'a> Entry<'a> {
    /// The module that is part of the app.
    pub(crate) fn built_in() -> Self {
        Self {
            program: "",
            state: ExportModuleState::BuiltIn,
            why: None,
            grants: Grants::default(),
        }
    }

    /// The program called `program`, which stands so.
    pub(crate) fn of(program: &'a str, standing: &Standing) -> Self {
        let (state, why, grants) = match standing {
            Standing::Allowed(grants) => (ExportModuleState::Allowed, None, *grants),
            Standing::New | Standing::Overlapping { .. } => (ExportModuleState::New, Some(NOT_ALLOWED), Grants::default()),
            Standing::Changed { .. } => (ExportModuleState::Changed, Some(CHANGED), Grants::default()),
            Standing::Lacking { .. } => (ExportModuleState::Lacking, Some(LACKING), Grants::default()),
        };
        Self { program, state, why: why.map(str::to_owned), grants }
    }
}

/// The module of `shape` with `formats` as the command lists it.
pub(crate) fn info(shape: &ShapeOwned, formats: &[FormatInfoOwned], entry: &Entry<'_>) -> ExportModuleInfoOwned {
    let group = |group: &SettingsGroupOwned| ExportGroupOwned { id: bounded(&group.id), label: bounded(&group.label) };
    ExportModuleInfoOwned {
        id: bounded(&shape.module),
        label: bounded(&shape.label),
        version: bounded(&shape.version),
        licence: bounded(&shape.licence),
        groups: first(shape.groups.iter().map(group)),
        formats: first(formats.iter().map(|info| bounded(&info.label))),
        program: bounded(entry.program),
        state: entry.state,
        why: entry.why.as_deref().map(bounded),
        permissions: first(shape.needs.permissions.iter().map(|asked| permission(asked, &entry.grants))),
    }
}

/// The program called `program` whose files do not read, for `why`.
pub(crate) fn unread(program: &str, why: &str) -> ExportModuleInfoOwned {
    ExportModuleInfoOwned {
        id: bounded(""),
        label: bounded(program),
        version: bounded(""),
        licence: bounded(""),
        groups: MaxLen::default(),
        formats: MaxLen::default(),
        program: bounded(program),
        state: ExportModuleState::Unusable,
        why: Some(bounded(why)),
        permissions: MaxLen::default(),
    }
}

/// `asked` with whether `grants` has it.
fn permission(asked: &PermissionOwned, grants: &Grants) -> ExportPermissionOwned {
    let (kind, size, device) = match &asked.kind {
        PermissionKindOwned::Memory(most) => (ExportPermissionKind::Memory, Some(*most), ""),
        PermissionKindOwned::TemporaryFiles(most) => (ExportPermissionKind::TemporaryFiles, Some(*most), ""),
        PermissionKindOwned::Gpu => (ExportPermissionKind::Gpu, None, ""),
        PermissionKindOwned::Network => (ExportPermissionKind::Network, None, ""),
        PermissionKindOwned::Device(device) => (ExportPermissionKind::Device, None, device.label.as_str()),
        PermissionKindOwned::Newer(_) => (ExportPermissionKind::Other, None, ""),
    };
    ExportPermissionOwned {
        kind,
        size,
        device: bounded(device),
        required: asked.required,
        granted: grants.covers(&asked.kind),
        reason: bounded(&asked.reason),
    }
}

//! `data.settings`, `set_setting` and `bring_in_old`: what a project sets for all who open it (DATA-11), and what it keeps in the
//! way of an older version.
//!
//! Where a value lies is [sw_data::settings]'. Which keys a project may set, and what they take, is
//! [sw_settings::project_keys]'; the model of a track and its band are [sw_data::track_settings]' (TL-385, TL-387). Here is who calls, on which
//! project, and that a change is in use at once.

use crate::asks::KEEPING_EXPORTS;
use crate::files::edited;
use crate::filled::{Reply, TABLE_TASK, writes_as};
use crate::host::{DataHost, DataSession};
use crate::shown::{self, CHANGING_A_SETTING};
use std::sync::Arc;
use sw_api_types::EntryRef;
use sw_calls::caller;
use sw_capture::Actor;
use sw_capture::eventfull_store::Store;
use sw_data::{settings, track_settings};
use sw_data_api::{
    DATA_REPLY_MAX, DataError, OldItems, ProjectSettingOwned, SETTINGS_PAGE_MAX, SettingError, SettingLayer, SettingPageOwned,
    SettingUseOwned,
};
use sw_data_jobs::JobSession;
use sw_exports_api::{EXPORT_SETTINGS_MAX, ExportRefused};
use sw_scripts::ScriptedSession;
use sw_scripts::ScriptsArea;
use sw_session_api::ChangeKind;
use sw_session_host::calls::cut;
use sw_session_host::host::blocking;
use sw_session_host::lock::locked;
use sw_settings::project_keys::{self, Became, EXPORT_GROUPS, Later, NotForProjects, ProjectValue};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;

/// What a setting takes in a reply beside its key, its value and its reason, as JSON.
const REST_JSON_MAX: usize = 128;

/// Why a value that does not read is not used.
const UNREADABLE: &str = "this version cannot read what the project keeps there";

fn why(why: SettingError) -> CallError<DataError> {
    CallError::Api(DataError::Setting { why })
}

/// Reads the settings of the project of `session` again. Where they are new they are in use from now on, and who follows the
/// session is told.
pub fn follow(process: &impl DataHost, session: &impl DataSession) {
    let store = Arc::clone(session.tapes().captures().store());
    let value = |stored: settings::Stored| ProjectValue { key: stored.key, value: stored.value.unwrap_or_default() };
    let values = settings::values(&store).into_iter().map(value).collect();
    if locked(process.settings()).use_project(session.id(), values) {
        // the analyses a lane offers and the format of an export are made of them
        session.tell(ChangeKind::Data);
        session.tell(ChangeKind::Jobs);
    }
}

pub(crate) fn list(process: &impl DataHost, cx: &CallContext, after: Option<&str>) -> Reply<SettingPageOwned> {
    let session = process.session_of(cx)?;
    let held = locked(process.settings());
    let mut rest = held
        .values_of(session.id())
        .filter(|(value, _)| after.is_none_or(|after| value.key.as_str() > after))
        .map(|(value, became)| told(value, became))
        .peekable();
    let (mut listed, mut takes) = (Vec::new(), REST_JSON_MAX);
    while let Some(next) = rest.peek() {
        takes = takes.saturating_add(json_len(next));
        if listed.len() == SETTINGS_PAGE_MAX || (takes > DATA_REPLY_MAX && !listed.is_empty()) {
            break;
        }
        listed.extend(rest.next());
    }
    let is_cut = rest.peek().is_some();
    let next = listed.last().filter(|_| is_cut).map(|last: &ProjectSettingOwned| last.key.clone());
    Ok(SettingPageOwned {
        settings: MaxLen::new(listed).expect("a page ends at SETTINGS_PAGE_MAX"),
        next,
    })
}

/// What `setting` takes in a reply as JSON.
fn json_len(setting: &ProjectSettingOwned) -> usize {
    let quoted = |text: &str| serde_json::Value::from(text).to_string().len();
    let why = match &setting.used {
        SettingUseOwned::Ignored { why } => quoted(why),
        _ => 0,
    };
    REST_JSON_MAX + quoted(&setting.key) + quoted(&setting.value) + why
}

/// `value`, and what `became` of it, as the command answers them.
fn told(value: &ProjectValue, became: &Became) -> ProjectSettingOwned {
    let used = match became {
        Became::Used => SettingUseOwned::Used,
        Became::Overruled(Later::Environment) => SettingUseOwned::Overruled { by: SettingLayer::Environment },
        Became::Overruled(Later::CommandLine) => SettingUseOwned::Overruled { by: SettingLayer::CommandLine },
        Became::NotForProjects(why) => SettingUseOwned::Ignored { why: short(&why.to_string()) },
        Became::Wrong(_) if value.value.is_empty() => SettingUseOwned::Ignored { why: short(UNREADABLE) },
        Became::Wrong(why) => SettingUseOwned::Ignored { why: short(why) },
    };
    ProjectSettingOwned { key: short(&value.key), value: short(&value.value), used }
}

/// The start of `text` that fits.
fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(cut(text, MAX).to_owned()).expect("cut to MAX")
}

/// Refuses a `key` that no project sets, and a `value` it does not take.
fn check(process: &impl DataHost, key: &str, value: &str) -> Reply<()> {
    if track_settings::of_model(key).is_some() {
        let is_file = track_settings::model_path(value).is_some();
        return if is_file { Ok(()) } else { Err(why(SettingError::WrongValue)) };
    }
    if track_settings::of_band(key).is_some() {
        return if track_settings::is_band_value(value) { Ok(()) } else { Err(why(SettingError::WrongValue)) };
    }
    project_keys::may_set(key).map_err(|error| {
        why(match error {
            NotForProjects::Unknown => SettingError::UnknownKey,
            NotForProjects::Never => SettingError::NotForProjects,
        })
    })?;
    project_keys::check_value(key, value).map_err(|_wrong| why(SettingError::WrongValue))?;
    if key == EXPORT_GROUPS {
        exports_json(value)
            .and_then(|json| sw_export::checked(&process.export_modules().modules(), json))
            .map_err(|_wrong| why(SettingError::WrongValue))?;
    }
    Ok(())
}

pub(crate) async fn set(process: &impl DataHost, cx: &CallContext, key: String, value: Option<String>) -> Reply<()> {
    if let Some(value) = &value {
        check(process, &key, value)?;
    }
    let session = process.session_of(cx)?;
    let seen = shown::held(process, cx, &*session, (CHANGING_A_SETTING, &settings::path_of(&key))).await?;
    write(process, cx, move |store, by| match value {
        Some(value) => settings::put(store, by, (&key, seen), &value).map(Some),
        None => settings::remove(store, by, (&key, seen)),
    })
    .await
}

/// Changes the settings of the caller's project by `edit`, and has the change in use at once.
async fn write(
    process: &impl DataHost,
    cx: &CallContext,
    edit: impl FnOnce(&Store, Actor) -> Result<Option<EntryRef>, DataError> + Send + 'static,
) -> Reply<()> {
    let session = process.session_of(cx)?;
    let me = caller(process.actors(), cx)?;
    let by = writes_as(&*session, me.id, me.kind);
    let store = Arc::clone(session.tapes().captures().store());
    let made = blocking(&**session.tasks(), TABLE_TASK, move || edit(&store, by)).await?.map_err(CallError::Api)?;
    if let Some(made) = made {
        edited(process, &session, made).await;
    }
    Ok(())
}

/// The export settings that `value`, the TOML of [EXPORT_GROUPS], holds, as the JSON object by group that the exports take.
pub(crate) fn exports_json(value: &str) -> Result<MaxLen<String, EXPORT_SETTINGS_MAX>, ExportRefused> {
    let groups = project_keys::export_groups(value).map_err(|_wrong| ExportRefused::Settings)?;
    let object = serde_json::Value::Object(groups.into_iter().collect());
    MaxLen::new(object.to_string()).map_err(|_long| ExportRefused::Settings)
}

/// The export settings that the project of `session` brings with it and that are in use; empty for none.
pub fn exports_of(process: &impl DataHost, session: &impl DataSession) -> Result<MaxLen<String, EXPORT_SETTINGS_MAX>, ExportRefused> {
    let value = locked(process.settings()).used(session.id(), EXPORT_GROUPS).map(str::to_owned);
    value.map_or_else(|| Ok(MaxLen::default()), |value| exports_json(&value))
}

/// Keeps `groups`, export settings as JSON that the modules took, as the caller's project's own; empty takes them out.
pub async fn keep_exports(process: &impl DataHost, cx: &CallContext, groups: &str) -> Reply<()> {
    let value = if groups.is_empty() { None } else { Some(exports_toml(groups)?) };
    let session = process.session_of(cx)?;
    let seen = shown::held(process, cx, &*session, (KEEPING_EXPORTS, &settings::path_of(EXPORT_GROUPS))).await?;
    write(process, cx, move |store, by| match value {
        Some(value) => settings::put(store, by, (EXPORT_GROUPS, seen), &value).map(Some),
        None if settings::is_set(store, EXPORT_GROUPS) => settings::remove(store, by, (EXPORT_GROUPS, seen)),
        None => Ok(None),
    })
    .await
}

/// `groups`, export settings as JSON, as the TOML a project keeps.
fn exports_toml(groups: &str) -> Reply<String> {
    sw_export::to_toml(groups).map_err(|_refused| why(SettingError::WrongValue))
}

/// What the project of `session` keeps in the way of an older version, and does not use; its scripts as they were last
/// followed. Export settings count while the project has none of its own.
pub(crate) fn old_items(process: &impl DataHost, session: &impl DataSession) -> OldItems {
    let scripts = process.scripting().old_of(session.id());
    OldItems { scripts, has_export_settings: has_old_exports(session) }
}

fn has_old_exports(session: &impl DataSession) -> bool {
    let tapes = session.tapes();
    let is_own = settings::is_set(tapes.captures().store(), EXPORT_GROUPS);
    !is_own && !tapes.old_export_settings().is_empty()
}

/// Brings in what the caller's project keeps in the way of an older version, by one entry, and answers what it was. The old
/// items stay as they are.
pub(crate) async fn bring_in_old(process: &Arc<impl DataHost>, cx: &CallContext) -> Reply<OldItems> {
    let session = process.session_of(cx)?;
    let has_export_settings = has_old_exports(&*session);
    let exports = if has_export_settings {
        let groups = session.tapes().old_export_settings();
        let edit = settings::putting(EXPORT_GROUPS, &exports_toml(&groups)?);
        Some(edit.map_err(CallError::Api)?)
    } else {
        None
    };
    let brought = ScriptsArea::new(process).bring_in_old(cx, exports).await;
    // another entry took a name in between
    let scripts = brought.map_err(|error| error.map_api(|_taken| DataError::Conflict))?;
    if has_export_settings || scripts.get() > 0 {
        session.tell(ChangeKind::Data);
        follow(&**process, &*session);
    }
    Ok(OldItems { scripts, has_export_settings })
}

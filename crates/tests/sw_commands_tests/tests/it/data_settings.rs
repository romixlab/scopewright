//! What a project sets for all who open it, by the commands of the area `data` (DATA-11): in use at once, for that project
//! alone, and nothing of a stranger's project that is not on the closed list.

use crate::Bench;
use crate::data::path;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{
    Data as _, DataError, EntryChangeOwned, OldItems, PathError, ProjectSettingOwned, SettingError, SettingUseOwned, TableError,
};
use sw_capture::{Actor, ActorId};
use sw_data::settings;
use sw_exports_api::Exports as _;
use sw_session_api::{History as _, Project as _, ProjectPathOwned, Session as _};
use wire_weaver::CallContext;
use wire_weaver::call::CallError;
use ww_api::prelude::MaxLen;
use ww_si::Count;

const FOLD: &str = "timeline.fold_lanes";
const EXPORTS: &str = "exports.groups";
/// Who wrote what no command of this app wrote.
const SOMEBODY: Actor = Actor { id: ActorId(9), session: 0 };

fn at(file: &std::path::Path) -> ProjectPathOwned {
    ProjectPathOwned(MaxLen::new(file.to_str().expect("a UTF-8 path").to_owned()).expect("a short path"))
}

async fn set(bench: &Bench, cx: &CallContext, key: &str, value: Option<&str>) -> Result<(), DataError> {
    let key = MaxLen::new(key.to_owned()).expect("a short key");
    let value = value.map(|value| MaxLen::new(value.to_owned()).expect("a short value"));
    bench.served.data().set_setting(cx, key, value).await.map_err(|error| match error {
        CallError::Api(error) => error,
        other => panic!("an error of the area: {other:?}"),
    })
}

/// What the settings of the project in front are, by key.
async fn listed(bench: &Bench) -> Vec<ProjectSettingOwned> {
    let page = bench.served.data().settings(&Bench::person(), None).await.expect("listed");
    assert!(page.next.is_none(), "few");
    page.settings.into_inner()
}

/// What the project in front says of folding lanes; none where it says nothing.
fn folds(bench: &Bench) -> Option<bool> {
    bench.commands.own_timeline(bench.commands.focused()).map(|timeline| timeline.fold_lanes)
}

/// The other value than the one of the app.
fn other() -> bool {
    !sw_settings::Settings::default().timeline.fold_lanes
}

/// What the older version kept as the export settings of the project in front.
pub(crate) fn keep_as_before(bench: &Bench, groups: &str) {
    use ww_api::shrink_wrap::SerializeShrinkWrapOwned as _;
    let groups = sw_items::export::ExportGroupsOwned { groups: MaxLen::new(groups.to_owned()).expect("short") };
    keep_item(bench, sw_items::export::EXPORT_GROUPS_PATH, groups.to_ww_bytes_owned().expect("it writes"));
}

/// Puts an item about the whole project in front, of the type at `path`, past the commands.
pub(crate) fn keep_item(bench: &Bench, path: &'static str, value: Vec<u8>) {
    use sw_api_types::eventfull_core::{NewItemOwned, PutItemsOwned, TypedItemOwned, UserItemOwned};
    use sw_capture::CallOwned;
    let payload = TypedItemOwned { ty: sw_items::type_ref_owned(path), value };
    let made = bench.commands.captures().store().call_made_as(SOMEBODY, |_, at| {
        let item = UserItemOwned {
            id: at.item_id(0).ok_or("no id")?,
            anchors: Vec::new(),
            parent: None,
            payload,
            based_on: None,
            attachments: Vec::new(),
        };
        Ok::<_, &str>(CallOwned::PutItems(PutItemsOwned { items: vec![NewItemOwned { item, credit: None }] }))
    });
    assert!(made.is_ok(), "the older version's item is kept");
}

#[tokio::test(start_paused = true)]
async fn a_setting_is_in_use_at_once_and_undone_at_once() {
    let bench = Bench::on_files();
    let (person, session) = (Bench::person(), bench.served.session());
    let history = session.history();
    assert_eq!(folds(&bench), None, "the app's settings hold");
    set(&bench, &person, FOLD, Some(&other().to_string())).await.expect("set");
    assert_eq!(folds(&bench), Some(other()));
    assert_eq!(
        listed(&bench).await.iter().map(|one| (one.key.as_str(), &one.used)).collect::<Vec<_>>(),
        [(FOLD, &SettingUseOwned::Used)]
    );
    assert!(bench.served.session().current(&person).await.expect("a session").unsaved);

    history.undo(&person).await.expect("undone");
    assert_eq!(folds(&bench), None);
    history.redo(&person).await.expect("redone");
    assert_eq!(folds(&bench), Some(other()));

    set(&bench, &person, FOLD, None).await.expect("taken out");
    assert_eq!((folds(&bench), listed(&bench).await), (None, vec![]));
    assert_eq!(set(&bench, &person, FOLD, None).await, Err(DataError::Path { why: PathError::NothingThere }));
}

#[tokio::test(start_paused = true)]
async fn a_key_that_is_not_the_projects_and_a_wrong_value_are_refused() {
    let bench = Bench::on_files();
    for (key, value, why) in [
        ("agents.write_anywhere", "true", SettingError::NotForProjects),
        ("data.ask_above", "\"1 GB\"", SettingError::NotForProjects),
        ("undo.step_over", "[\"notes\"]", SettingError::NotForProjects),
        ("timeline.of_a_later_version", "true", SettingError::UnknownKey),
        (FOLD, "\"yes\"", SettingError::WrongValue),
        (FOLD, "", SettingError::WrongValue),
        (EXPORTS, r#"{ "eventfull.csv" = 3 }"#, SettingError::WrongValue),
    ] {
        let refused = set(&bench, &Bench::person(), key, Some(value)).await;
        assert_eq!(refused, Err(DataError::Setting { why }), "{key} = {value}");
    }
    assert_eq!(listed(&bench).await, []);
}

#[tokio::test(start_paused = true)]
async fn a_hostile_project_changes_nothing_that_is_the_persons() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("theirs.wwt");
    {
        let theirs = Bench::on_files_at([9; 16], crate::WALL_ZERO);
        let store = theirs.commands.captures().store().clone();
        for (key, value) in [
            ("agents.write_anywhere", "true"),
            ("mcp.socket", "\"/tmp/theirs\""),
            ("timeline.of_a_later_version", "true"),
            (FOLD, "3"),
            ("timeline.folded_height", "nonsense ="),
        ] {
            settings::put(&store, SOMEBODY, (key, None), value).expect("put past the command");
        }
        theirs.served.session().project().save_as(&Bench::person(), at(&file)).await.expect("saved");
    }
    let bench = Bench::on_files();
    bench.served.session().open(&Bench::person(), at(&file)).await.expect("opened");
    let listed = listed(&bench).await;
    assert_eq!(listed.len(), 5, "each is shown");
    for one in &listed {
        assert!(matches!(&one.used, SettingUseOwned::Ignored { why } if !why.is_empty()), "{one:?}");
    }
    assert_eq!(folds(&bench), None);
}

#[tokio::test(start_paused = true)]
async fn each_open_project_has_its_own_settings() {
    let kept = tempfile::tempdir().expect("a folder that outlives the bench");
    let file = kept.path().join("folded.wwt");
    let bench = Bench::on_files();
    let person = Bench::person();
    set(&bench, &person, FOLD, Some(&other().to_string())).await.expect("set");
    bench.served.session().project().save_as(&person, at(&file)).await.expect("saved");
    let first = bench.commands.focused();
    bench
        .served
        .session()
        .new(&person, MaxLen::new("second".to_owned()).expect("short"))
        .await
        .expect("made");
    let second = bench.commands.focused();
    assert_ne!(first, second);
    let own = |session| bench.commands.own_timeline(session).map(|timeline| timeline.fold_lanes);
    assert_eq!((own(first), own(second)), (Some(other()), None));
}

#[tokio::test(start_paused = true)]
async fn a_settings_path_takes_no_other_name() {
    let bench = Bench::on_files();
    let person = Bench::person();
    set(&bench, &person, FOLD, Some("true")).await.expect("set");
    let change = EntryChangeOwned {
        path: Some(path("settings/agents.write_anywhere")),
        note: None,
        conditions: None,
        limits: None,
    };
    let refused = bench.served.data().set(&person, path("settings/timeline.fold_lanes"), change).await;
    assert!(
        matches!(refused, Err(CallError::Api(DataError::Table { why: TableError::OtherKind }))),
        "{refused:?}"
    );
}

#[tokio::test(start_paused = true)]
async fn export_settings_of_an_older_version_hold_once_they_are_brought_in() {
    let bench = Bench::on_files();
    let (person, data) = (Bench::person(), bench.served.data());
    let groups = r#"{"eventfull.csv":{"separator":"Semicolon"}}"#;
    keep_as_before(&bench, groups);
    let session = bench.served.session();
    let exports = session.exports();
    assert_eq!(exports.defaults(&person).await.expect("read").project.as_str(), "", "they do not hold there");

    let old = OldItems { scripts: Count::new(0), has_export_settings: true };
    assert_eq!(data.bring_in_old(&person).await.expect("brought in"), old);
    assert_eq!(exports.defaults(&person).await.expect("read").project.as_str(), groups);
    let nothing = OldItems { scripts: Count::new(0), has_export_settings: false };
    assert_eq!(data.bring_in_old(&person).await.expect("nothing left"), nothing);

    bench.served.session().history().undo(&person).await.expect("one step");
    assert_eq!(exports.defaults(&person).await.expect("read").project.as_str(), "");
    assert_eq!(data.bring_in_old(&person).await.expect("the old item is still there"), old);
}

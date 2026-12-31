use super::{all_importers, chosen, entries, importers};
use eventfull_reader_api::ReaderInfoOwned;
use sw_data_api::{
    IMPORTER_ABOUT_MAX, IMPORTER_NAME_MAX, IMPORTERS_PER_MODULE_MAX, ImporterEntryOwned, ImporterError, ImporterMakes, ImporterState,
    READER_EXTENSIONS_MAX, StepRefOwned,
};
use sw_modules::{InUse, ReaderModule, VIEWERS, WaitingReaders};
use sw_readers::{CSV, IMPORTERS, MODULE, SOUND, SOUND_RAW};
use ww_api::prelude::MaxLen;

const OTHER: &str = "org.example.logs";
/// How many importers the app has itself: its readers and its viewers.
const OWN: usize = IMPORTERS.len() + VIEWERS.len();

fn named(module: &str, id: &str) -> StepRefOwned {
    StepRefOwned {
        module: MaxLen::new(module.to_owned()).expect("a short id"),
        id: MaxLen::new(id.to_owned()).expect("a short id"),
    }
}

fn reader(id: &str, label: &str) -> ReaderInfoOwned {
    ReaderInfoOwned {
        id: id.to_owned(),
        label: label.to_owned(),
        about: format!("Reads {label}."),
        extensions: vec!["lgx".to_owned()],
        signatures: vec![],
        settings: vec![],
    }
}

/// A program in use with `offers`. It is never started.
fn program(offers: Vec<ReaderInfoOwned>) -> ReaderModule {
    let mut module = InUse::own().readers.remove(0);
    (module.id, module.label, module.version) = (OTHER.to_owned(), "Logs".to_owned(), "2.1.0".to_owned());
    (module.is_program, module.offers) = (true, offers);
    module
}

fn with(module: ReaderModule) -> InUse {
    let mut modules = InUse::own();
    modules.readers.push(module);
    modules
}

fn ids(all: &[ImporterEntryOwned]) -> Vec<&str> {
    all.iter().map(|entry| entry.importer.id.as_str()).collect()
}

#[test]
fn the_apps_own_come_first_by_their_names() {
    let all = all_importers(&with(program(vec![reader("lines", "Lines")])));
    let (own, others) = all.split_at(OWN);
    assert!(own.iter().all(|entry| entry.module.is_none() && entry.importer.module.as_str() == MODULE));
    assert!(own.iter().all(|entry| entry.state == ImporterState::Ready && !entry.says_extensions.is_empty()));
    for (entry, row) in own.iter().zip(IMPORTERS) {
        assert_eq!(
            (entry.says_label.as_str(), entry.says_about.as_str()),
            (row.name, row.about),
            "no text of the app is cut"
        );
    }
    let [lines] = others else { panic!("one of the module: {others:?}") };
    assert_eq!(lines.importer, named(OTHER, "lines"));
    assert_eq!((lines.makes, lines.state), (ImporterMakes::Tables, ImporterState::Ready));
    let module = lines.module.as_ref().expect("it says where it comes from");
    assert_eq!(
        (module.says_label.as_str(), module.says_version.as_str(), module.is_program),
        ("Logs", "2.1.0", true)
    );
}

#[test]
fn a_module_that_goes_takes_its_importers_along() {
    assert_eq!(ids(&all_importers(&InUse::own())).len(), OWN);
    assert!(ids(&all_importers(&with(program(vec![reader("lines", "Lines")])))).contains(&"lines"));
}

#[test]
fn one_that_waits_is_named_to_the_person_alone() {
    let mut modules = InUse::own();
    modules.waiting_readers.push(WaitingReaders {
        id: OTHER.to_owned(),
        label: "Logs".to_owned(),
        version: "2.1.0".to_owned(),
        offers: vec![reader("lines", "Lines")],
    });
    let all = all_importers(&modules);
    let shown = all.last().expect("some");
    assert_eq!((shown.state, shown.says_label.as_str()), (ImporterState::Waits, "Lines"));

    let page = importers(&modules, None);
    let told = page.importers.last().expect("some");
    assert_eq!((&told.importer, told.state), (&shown.importer, ImporterState::Waits));
    assert!(told.says_label.is_empty() && told.says_about.is_empty() && told.says_extensions.is_empty());
    let module = told.module.as_ref().expect("one of a module");
    assert!(module.says_label.is_empty() && module.says_version.is_empty());
    assert_eq!(chosen(&modules, &shown.importer, ("", false)), Err(ImporterError::Waits));
}

#[test]
fn the_texts_of_a_module_are_cut_and_clean() {
    let mut hostile = reader("audio", "Audio\n\u{202e}\u{0}  File");
    hostile.about = "long ".repeat(200);
    hostile.extensions = ["*", "a b", "TXT", "txt", "../x", ""].map(str::to_owned).to_vec();
    hostile.extensions.extend((0..100).map(|at| format!("e{at}")));
    let long = reader("long", &"x".repeat(500));
    let all = all_importers(&with(program(vec![hostile, long, reader("no plain id", "Hidden")])));
    let [audio, long] = &all[OWN..] else { panic!("two can be listed") };
    assert_eq!(audio.says_label.as_str(), "Audio File");
    assert!(audio.module.is_some(), "it is told apart from the app's own Audio");
    assert!(audio.says_about.len() <= IMPORTER_ABOUT_MAX && audio.says_about.ends_with('…'));
    assert_eq!((audio.says_extensions[0].as_str(), audio.says_extensions[1].as_str()), ("txt", "e0"));
    assert_eq!(audio.says_extensions.len(), READER_EXTENSIONS_MAX);
    assert!(long.says_label.len() <= IMPORTER_NAME_MAX);
}

#[test]
fn a_module_lists_so_many_and_the_rest_is_counted() {
    let max = IMPORTERS_PER_MODULE_MAX.get();
    let offers = (0..max + 5).map(|at| reader(&format!("r{at}"), &format!("Reader {at}"))).collect();
    let modules = with(program(offers));
    let (all, unfit) = entries(&modules, false);
    assert_eq!((all.len(), unfit), (OWN + max as usize, 5));

    let (mut from, mut paged) = (None, Vec::new());
    loop {
        let page = importers(&modules, from);
        assert_eq!(page.unfit.get(), 5);
        paged.extend(page.importers.into_inner());
        from = page.next;
        if from.is_none() {
            break;
        }
    }
    assert_eq!(paged, all, "the pages lead through all of them");
}

#[test]
fn a_page_has_those_that_work_there_and_shows_the_others_off() {
    let (all, _) = entries(&InUse::own(), true);
    assert_eq!(all.len(), OWN, "none is hidden");
    let state = |id: &str| all.iter().find(|entry| entry.importer.id.as_str() == id).map(|entry| entry.state);
    assert_eq!((state(CSV), state(SOUND)), (Some(ImporterState::Ready), Some(ImporterState::NotHere)));
    assert_eq!(chosen(&InUse::own(), &named(MODULE, SOUND), ("", true)), Err(ImporterError::NotHere));
}

#[test]
fn a_command_chooses_one_by_its_id_with_its_settings() {
    let own = InUse::own();
    let sound = chosen(&own, &named(MODULE, SOUND), ("", false)).expect("there");
    assert_eq!((sound.reader.as_str(), sound.makes), (SOUND, ImporterMakes::Tracks));
    let raw = chosen(&own, &named(MODULE, SOUND_RAW), ("", false)).expect("its defaults count");
    assert_eq!(raw.settings.len(), 1, "it has one group");
    let bad = r#"{"no.such.group": {}}"#;
    assert_eq!(chosen(&own, &named(MODULE, CSV), (bad, false)), Err(ImporterError::Settings));
    assert_eq!(chosen(&own, &named(MODULE, "punched-cards"), ("", false)), Err(ImporterError::NoSuchImporter));

    let sends = program(vec![reader("lines", "Lines")]).with_network(true);
    assert_eq!(
        chosen(&with(sends), &named(OTHER, "lines"), ("", false)),
        Err(ImporterError::WindowOnly),
        "no command gives it a file"
    );
}

#[test]
fn a_viewer_is_an_importer_that_keeps_its_files() {
    let all = all_importers(&InUse::own());
    for viewer in VIEWERS {
        let entry = all.iter().find(|entry| entry.importer.id.as_str() == viewer.id).expect("it is listed");
        assert_eq!(
            (entry.makes, entry.says_about.as_str()),
            (ImporterMakes::File, viewer.about),
            "no text of it is cut"
        );
        assert_eq!(all.iter().filter(|other| other.importer == entry.importer).count(), 1, "no reader has its id");
    }
    let picture = named(MODULE, "picture");
    assert_eq!(chosen(&InUse::own(), &picture, ("", true)).expect("on a page too").makes, ImporterMakes::File);
    assert_eq!(chosen(&InUse::own(), &picture, (r#"{"a": {}}"#, false)), Err(ImporterError::Settings));
}

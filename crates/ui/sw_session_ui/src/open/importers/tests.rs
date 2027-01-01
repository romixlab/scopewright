use super::{Importers, KEPT_MENU, MENU_MODULES_MAX, MODULE_MENUS, TABLES_MENU, TRACKS_MENU};
use crate::open::{Filter, PickKind};
use std::path::Path;
use sw_api::sw_data_api::{ImporterEntryOwned, ImporterMakes, ImporterState, StepModuleInfoOwned, StepRefOwned};
use sw_modules::VIEWERS;
use sw_readers::{CAN_LOG, CSV, FST, GHW, IMPORTERS, LABSPEC, MCAP, MODULE, Makes, PACKETS, SALEAE, SIGROK, SOUND, SOUND_RAW, VCD};
use ve_basics::actions::Actions;
use ww_api::prelude::MaxLen;

fn short<const MAX: usize>(text: &str) -> MaxLen<String, MAX> {
    MaxLen::new(text.to_owned()).expect("a short text")
}

/// The importer `id` of the module `module`, for files that end in `endings`.
fn entry((module, id): (&str, &str), label: &str, endings: &[&str]) -> ImporterEntryOwned {
    ImporterEntryOwned {
        importer: StepRefOwned { module: short(module), id: short(id) },
        module: None,
        says_label: short(label),
        says_about: short("Reads them"),
        says_extensions: MaxLen::new(endings.iter().map(|ending| short(ending)).collect()).expect("few"),
        makes: ImporterMakes::Tables,
        state: ImporterState::Ready,
    }
}

/// The app's own importers, with the endings that their readers give.
fn own() -> Vec<ImporterEntryOwned> {
    let module = sw_readers::built_in();
    let readers = module.readers().readers;
    let of = |importer: &sw_readers::OwnImporter| {
        let info = readers.iter().find(|info| info.id == importer.reader).expect("its reader");
        let endings: Vec<&str> = info.extensions.iter().map(String::as_str).collect();
        let makes = match importer.makes {
            Makes::Tracks => ImporterMakes::Tracks,
            Makes::Tables => ImporterMakes::Tables,
            Makes::Both => ImporterMakes::Both,
        };
        ImporterEntryOwned {
            makes,
            ..entry((MODULE, importer.reader), importer.name, &endings)
        }
    };
    let kept = VIEWERS.iter().map(|viewer| ImporterEntryOwned {
        makes: ImporterMakes::File,
        ..entry((MODULE, viewer.id), viewer.name, viewer.extensions)
    });
    IMPORTERS.iter().map(of).chain(kept).collect()
}

/// An importer of a module called Lab, for files that end in `ending`.
fn of_module(id: &str, label: &str, ending: &str) -> ImporterEntryOwned {
    let lab = StepModuleInfoOwned {
        says_label: short("Lab"),
        says_version: short("1.2.0"),
        is_program: true,
        has_network: false,
    };
    ImporterEntryOwned {
        module: Some(lab),
        ..entry(("org.example.lab", id), label, &[ending])
    }
}

fn with(more: impl IntoIterator<Item = ImporterEntryOwned>) -> Importers {
    Importers::new(own().into_iter().chain(more).collect())
}

/// The labels of the menu `id`.
fn labels(actions: &Actions, id: &str) -> Vec<String> {
    let entries = actions.dynamic(id).map(|menu| menu.entry_list().to_vec());
    entries.unwrap_or_default().iter().map(|entry| entry.label().to_owned()).collect()
}

fn names(filters: &[Filter]) -> Vec<&str> {
    filters.iter().map(|filter| filter.label.as_str()).collect()
}

#[test]
fn the_menu_has_every_importer_without_an_action_by_what_it_makes() {
    let mut actions = Actions::from_list([]);
    with([of_module("spectra", "Spectra", "spx")]).show_in(&mut actions, None);
    assert_eq!(
        labels(&actions, TRACKS_MENU.0),
        [
            "CAN log…",
            "MCAP…",
            "VCD…",
            "FST…",
            "GHW…",
            "sigrok…",
            "Saleae Logic 2…",
            "Raw samples…"
        ]
    );
    assert_eq!(labels(&actions, TABLES_MENU.0), ["LabSpec spectrum…", "Spectra, from Lab…"]);
    assert_eq!(labels(&actions, KEPT_MENU.0), ["Picture…", "Note…", "Text…"]);
    let entries = actions.dynamic(TABLES_MENU.0).expect("it is there").entry_list().to_vec();
    assert_eq!((entries[0].mark_text(), entries[1].mark_text()), (Some("tables"), Some("module")));
    assert!(entries[1].tooltip_text().contains("From the module Lab 1.2.0"));
    with([]).show_in(&mut actions, None);
    assert_eq!(labels(&actions, TABLES_MENU.0), ["LabSpec spectrum…"], "the module went");
}

#[test]
fn a_module_that_calls_its_importer_as_one_of_the_app_is_still_named() {
    let importers = with([of_module(SOUND, "Audio", "wav")]);
    let mut actions = Actions::from_list([]);
    importers.show_in(&mut actions, None);
    assert!(labels(&actions, TABLES_MENU.0).contains(&"Audio, from Lab…".to_owned()));
    assert!(importers.endings().opens(Path::new("a.wav")), "a sound opens as before");
    let sounds = &importers.ask(PickKind::Audio).filters[0].endings;
    assert_eq!(sounds.iter().filter(|ending| *ending == "wav").count(), 1);
}

#[test]
fn an_importer_that_cannot_be_used_is_off_with_the_reason() {
    let waits = ImporterEntryOwned {
        state: ImporterState::Waits,
        ..of_module("spectra", "Spectra", "spx")
    };
    let key = "org.example.lab/spectra";
    let importers = with([waits]);
    let mut actions = Actions::from_list([]);
    importers.show_in(&mut actions, None);
    let entry = |actions: &Actions| {
        let menu = actions.dynamic(TABLES_MENU.0).expect("it is there");
        menu.entry_list().iter().find(|entry| entry.key() == key).expect("it is listed").clone()
    };
    assert!(entry(&actions).enabled().is_err_and(|why| why.contains("Module programs")));
    assert!(importers.chosen(key).is_some_and(|chosen| chosen.is_err()));
    assert!(!importers.endings().is_for_window(Path::new("a.spx")), "nobody allowed its files yet");
    with([of_module("spectra", "Spectra", "spx")]).show_in(&mut actions, Some("No dialog"));
    assert_eq!(entry(&actions).enabled(), Err("No dialog"));
    assert!(importers.chosen("org.example.lab/gone").is_none());
}

#[test]
fn many_importers_of_modules_have_a_menu_of_their_own_with_all_of_them() {
    let many = |count: usize| (0..count).map(|k| of_module(&format!("r{k}"), &format!("Reader {k}"), "spx"));
    let mut actions = Actions::from_list([]);
    with(many(MENU_MODULES_MAX)).show_in(&mut actions, None);
    assert_eq!(labels(&actions, TABLES_MENU.0).len(), MENU_MODULES_MAX + 1);
    assert!(labels(&actions, MODULE_MENUS[0].0).is_empty());
    with(many(MENU_MODULES_MAX + 1)).show_in(&mut actions, None);
    assert_eq!(labels(&actions, TABLES_MENU.0), ["LabSpec spectrum…"]);
    assert_eq!(labels(&actions, MODULE_MENUS[0].0).len(), MENU_MODULES_MAX + 1, "all of them, none is left out");
    with(many(300)).show_in(&mut actions, None);
    let listed: usize = MODULE_MENUS.iter().map(|(id, _)| labels(&actions, id).len()).sum();
    assert_eq!(listed, 300);
}

#[test]
fn open_asks_for_a_project_or_a_report_import_audio_asks_for_sound_files() {
    let importers = with([]);
    let project = importers.ask(PickKind::Project).filters;
    assert_eq!(project, [Filter::new("Projects and reports", ["wwt", "zip"])]);
    let audio = importers.ask(PickKind::Audio).filters;
    assert_eq!(names(&audio), ["Sound files"]);
    assert!(["wav", "mp3"].iter().all(|ending| audio[0].endings.iter().any(|known| known == ending)));
}

#[test]
fn import_a_file_shows_every_kind_first_and_can_show_all() {
    let filters = with([of_module("spectra", "Spectra", "spx")]).ask(PickKind::Any).filters;
    assert_eq!(
        names(&filters),
        [
            "All that can be imported",
            "Sound files",
            "Tables",
            "Network captures",
            "CAN logs",
            "DBC files",
            "MCAP",
            "VCD",
            "FST",
            "GHW",
            "sigrok",
            "Saleae Logic 2",
            "Raw samples",
            "Picture",
            "Note",
            "Text",
            "Robots and meshes",
            "Spectra, from Lab",
            "All files"
        ]
    );
    let every = &filters[0].endings;
    assert!(
        [
            "wav", "csv", "ngs", "pcapng", "log", "mcap", "vcd", "fst", "ghw", "sr", "sal", "bin", "raw", "spx", "png", "md", "dbc",
            "urdf", "stl"
        ]
        .iter()
        .all(|ending| every.iter().any(|known| known == ending))
    );
    assert_eq!(every.iter().filter(|ending| *ending == "asc").count(), 1, "each once");
}

#[test]
fn a_robot_is_asked_for_by_the_endings_of_robots_and_meshes_and_of_xml() {
    let filters = with([]).ask(PickKind::Model).filters;
    assert_eq!(names(&filters), ["Robots and meshes", "All files"]);
    let has = |ending: &str| filters[0].endings.iter().any(|known| known == ending);
    assert!(["urdf", "sdf", "mjcf", "xml", "stl"].into_iter().all(has));
}

#[test]
fn an_importer_asks_for_its_own_files_first() {
    let importers = with([of_module("spectra", "Spectra", "spx")]);
    let chosen = importers.chosen("org.example.lab/spectra").expect("it is there").expect("it can be used");
    assert_eq!(chosen.ask.filters, [Filter::new("Spectra, from Lab", ["spx"]), Filter::new("All files", ["*"])]);
    assert!(!chosen.opens_at_once);
    let own = |id: &str| importers.chosen(&format!("{MODULE}/{id}")).expect("it is there").expect("it can be used");
    assert!(own(CAN_LOG).opens_at_once && own(PACKETS).opens_at_once);
    assert!(own(MCAP).opens_at_once);
    for waves in [VCD, FST, GHW] {
        assert!(!own(waves).opens_at_once, "the window asks which scopes of {waves}");
    }
    assert!(own(SIGROK).opens_at_once);
    assert!(
        !own(SALEAE).opens_at_once,
        "a table may end as its files do, and a .sal is refused with the way out"
    );
    assert_eq!(own(MCAP).ask.filters, [Filter::new("MCAP", ["mcap"]), Filter::new("All files", ["*"])]);
    let log = own(CAN_LOG).ask;
    assert_eq!(log.kind, PickKind::Packets, "several, with DBC files");
    assert_eq!(names(&log.filters), ["CAN log", "CAN logs and DBC files", "DBC files", "All files"]);
    let capture = importers.ask(PickKind::Packets).filters;
    assert_eq!(
        names(&capture),
        ["Network captures", "CAN logs", "CAN logs and DBC files", "DBC files", "All files"]
    );
    assert!(!own(SOUND_RAW).opens_at_once && !own(CSV).opens_at_once && !own(LABSPEC).opens_at_once);
    assert!(own("picture").is_kept && !own("picture").opens_at_once && !own(CSV).is_kept);
}

#[test]
fn the_name_of_a_dropped_file_says_who_takes_it() {
    let importers = with([of_module("spectra", "Spectra", "spx")]);
    let endings = importers.endings();
    for opened in ["a.wwt", "a.zip", "a.WAV", "a.pcap", "a.log"] {
        assert!(endings.opens(Path::new(opened)) && !endings.is_for_window(Path::new(opened)), "{opened}");
    }
    for asked in ["a.csv", "a.ngs", "a.raw", "a.spx", "a.png", "a.JPG", "a.md"] {
        assert!(!endings.opens(Path::new(asked)) && endings.is_for_window(Path::new(asked)), "{asked}");
    }
    let either = Path::new("a.asc");
    assert!(endings.is_either(either) && !endings.opens(either) && !endings.is_for_window(either));
    assert!(!endings.is_for_window(Path::new("a.webp")) && !endings.is_for_window(Path::new("raw")));
}

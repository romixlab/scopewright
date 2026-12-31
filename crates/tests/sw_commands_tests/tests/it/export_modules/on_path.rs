//! Programs named `scopewright-NAME` on PATH (DATA-24), on a PATH made for the test: listed, never allowed by a command, and
//! gone with the setting.

use super::{ExportsApart, MODULE, PROGRAM, row};
use crate::Bench;
use eventfull_module_host::{Relay, Standing};
use std::path::PathBuf;
use std::sync::Arc;
use sw_api::Scopewright as _;
use sw_export_programs::Place;
use sw_exports_api::{ExportModuleState, Exports as _};
use sw_session_api::Session as _;
use sw_settings::ExportsSettings;

/// A bench whose looks for programs run at once.
fn bench() -> Bench {
    Bench::on_files_on(Arc::new(ExportsApart(tokio::runtime::Handle::current())))
}

/// Puts the program with the bad formats into a folder of `bench` under a name of a module on PATH. That folder.
fn install(bench: &Bench) -> PathBuf {
    let folder = bench.root.path().join("bin");
    std::fs::create_dir_all(&folder).expect("a folder of the scratch folder");
    #[cfg(unix)]
    std::fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(0o755)).expect("a folder of the test");
    let installed = folder.join(format!("scopewright-bad{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(PROGRAM, &installed).expect("the program installed");
    let shaped = std::process::Command::new(&installed).arg("--shape").status().expect("it runs");
    assert!(shaped.success(), "the program writes its shape file");
    folder
}

fn use_programs(bench: &Bench) {
    bench.commands.use_export_programs(Relay { program: PROGRAM.into(), command: "relay".into() });
}

fn is_listed(bench: &Bench) -> bool {
    !bench.commands.module_programs().programs().programs.is_empty()
}

#[tokio::test]
async fn an_agent_reads_that_a_program_on_path_waits_and_allows_nothing() {
    let bench = bench();
    let folder = install(&bench);
    bench.commands.search_programs_on_path(folder.into_os_string());
    use_programs(&bench);

    let session = bench.served.session();
    let listed = session.exports().modules(&Bench::agent()).await.expect("an agent reads the list");
    let module = listed.iter().find(|module| module.id.as_str() == MODULE).expect("it is listed");
    assert_eq!(module.state, ExportModuleState::New);
    let row = row(&bench);
    assert_eq!(row.place, Place::Path);
    assert_eq!(row.module.expect("its files read").1, Standing::New, "to read the list allows nothing");
}

#[tokio::test]
async fn the_setting_takes_the_programs_on_path_out_and_brings_them_back() {
    let bench = bench();
    let folder = install(&bench);
    let on_path = |path_programs| ExportsSettings { path_programs, ..ExportsSettings::default() };
    bench.commands.use_export_settings(&on_path(false));
    bench.commands.search_programs_on_path(folder.into_os_string());
    use_programs(&bench);
    assert!(!is_listed(&bench), "it was off before the first look");
    bench.commands.use_export_settings(&on_path(true));
    assert!(is_listed(&bench), "a change of the setting looks by itself");
    bench.commands.use_export_settings(&on_path(false));
    assert!(!is_listed(&bench));
}

#[tokio::test]
async fn a_program_put_on_path_later_is_found_by_a_look() {
    let bench = bench();
    bench.commands.search_programs_on_path(bench.root.path().join("bin").into_os_string());
    use_programs(&bench);
    assert!(!is_listed(&bench));
    install(&bench);
    bench.commands.module_programs().look_again();
    assert!(is_listed(&bench));
}

/// A test, a server or a tool that gives no PATH never reads that of its PC.
#[tokio::test]
async fn without_a_path_given_no_folder_of_path_is_read() {
    let bench = bench();
    install(&bench);
    use_programs(&bench);
    let shown = bench.commands.module_programs().programs();
    assert!(shown.programs.is_empty() && *shown.on_path == sw_export_programs::OnPath::default());
}

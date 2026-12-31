//! The entries that modules put into the app's menus, as an agent lists them: `data.module_entries` (DATA-25).

use crate::Bench;
use sw_api::Scopewright as _;
use sw_api::sw_data_api::{Data as _, ModuleEntryOwned};
use sw_module_entries::made::{a_step, entry, on_table, with, work};
use sw_modules::InUse;

async fn listed(bench: &Bench) -> Vec<ModuleEntryOwned> {
    let page = bench.served.data().module_entries(&Bench::agent(), None).await.expect("it lists them");
    assert_eq!((page.next, page.left_out.get(), page.unfit.get()), (None, 0, 0));
    page.entries.into_inner()
}

/// What the menus of the app's windows are made of.
fn in_menus(bench: &Bench) -> Vec<ModuleEntryOwned> {
    bench.commands.module_entries().into_iter().map(|entry| entry.told).collect()
}

#[tokio::test(start_paused = true)]
async fn an_agent_sees_the_entries_of_the_menus_with_the_same_reasons() {
    let bench = Bench::on_files();
    assert_eq!(listed(&bench).await, [], "the app's own modules name none");
    bench.commands.use_modules(with(vec![
        entry("smooth", vec![on_table(&[("gain", "dB")])], a_step()),
        entry("later", vec![on_table(&[])], work("other_api", "x")),
    ]));
    let told = listed(&bench).await;
    assert_eq!(told, in_menus(&bench));
    let off: Vec<_> = told.iter().map(|entry| entry.places[0].off.as_ref().map(|off| off.as_str())).collect();
    assert_eq!(off, [None, Some("the app runs no work of the contract other_api yet")]);
}

#[tokio::test(start_paused = true)]
async fn a_module_turned_off_takes_its_entries_away() {
    let bench = Bench::on_files();
    bench.commands.use_modules(with(vec![entry("smooth", vec![on_table(&[])], a_step())]));
    assert_eq!(listed(&bench).await.len(), 1);
    bench.commands.use_modules(InUse::own());
    assert_eq!((listed(&bench).await, in_menus(&bench)), (vec![], vec![]));
}

//! The panel with another PC picked, by its labels and clicks (AI-32, AI-38).

use super::looked::Look;
use super::panel::{Now, StartAsk, What};
use super::shared::Pc;
use super::{Place, StartPage};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_agent::{FarPrograms, Preset};

const NAMES: [&str; 4] = ["Claude", "Codex", "Gemini", "Shell"];

/// The panel, and what the person asked it for last.
struct Panel {
    page: StartPage,
    asked: Option<StartAsk>,
}

/// The panel of a PC whose ssh settings name six hosts, with `pc` picked and the look there as `there`.
fn panel(pc: Option<&str>, there: Option<Look>) -> Harness<'static, Panel> {
    let mut page = StartPage { is_known: true, there, ..StartPage::default() };
    page.known.hosts = ["build", "lab", "desk", "scope-pi", "attic", "garage"].map(str::to_owned).into();
    page.picks.pc = pc.map(|host| Pc { host: host.to_owned(), folder: String::new() });
    let mut h = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(egui::vec2(320.0, 900.0))
        .build_ui_state(
            |ui, panel: &mut Panel| {
                let asked = panel.page.panel(ui, &Now::default(), &mut false);
                panel.asked = asked.or(panel.asked);
            },
            Panel { page, asked: None },
        );
    h.run_steps(4);
    h
}

fn click(h: &mut Harness<'_, Panel>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(8);
}

/// Whether the panel has a text with `words`; a spinner repeats the one beside it.
fn says(h: &Harness<'_, Panel>, words: &str) -> bool {
    h.query_all_by_label_contains(words).count() > 0
}

/// The programs whose cards are off.
fn off(h: &Harness<'_, Panel>) -> Vec<&'static str> {
    NAMES.into_iter().filter(|name| h.get_by_label(name).accesskit_node().is_disabled()).collect()
}

fn picked<'a>(h: &'a Harness<'_, Panel>) -> Option<&'a str> {
    h.state().page.picks.pc.as_ref().map(|pc| pc.host.as_str())
}

#[test]
fn a_host_of_the_ssh_settings_is_picked_with_a_click_and_left_with_another() {
    let mut h = panel(None, None);
    assert!(h.query_by_label("Look again there").is_none(), "this PC is looked at by itself");
    click(&mut h, "lab");
    assert_eq!(picked(&h), Some("lab"));
    assert!(says(&h, "Looking which programs lab has"));
    click(&mut h, "This PC");
    assert_eq!(picked(&h), None);
}

#[test]
fn a_long_list_lies_under_a_fold_with_a_search() {
    let mut h = panel(None, None);
    assert!(h.query_by_label("attic").is_none(), "it is folded");
    click(&mut h, "3 more PCs");
    assert!(h.query_by_label("scope-pi").is_some() && h.query_by_label("attic").is_some());
    h.get_by_label("Find a PC").focus();
    h.run_steps(2);
    h.get_by_label("Find a PC").type_text("ATT");
    h.run_steps(4);
    assert!(h.query_by_label("scope-pi").is_none(), "only what has the text");
    click(&mut h, "attic");
    assert_eq!(picked(&h), Some("attic"));
    assert!(h.query_by_label("2 more PCs").is_some(), "the picked one shows with the first ones");
}

#[test]
fn every_card_is_on_while_the_app_looks_and_when_ssh_would_ask() {
    let looks = [
        (None, "Looking which programs"),
        (Some(Look::Runs), "Looking which programs"),
        (Some(Look::Asks), "ssh asks in the tile"),
        (Some(Look::Unknown("no answer came".to_owned())), "no answer came"),
    ];
    for (there, words) in looks {
        let h = panel(Some("build"), there);
        assert!(off(&h).is_empty(), "{words}: {:?}", off(&h));
        assert!(says(&h, words), "{words}");
    }
}

#[test]
fn a_program_that_pc_lacks_is_off_with_the_way_to_get_it() {
    let found = FarPrograms::new(vec![Preset::Claude, Preset::Gemini]);
    let mut h = panel(Some("build"), Some(Look::Has(found)));
    assert_eq!(off(&h), ["Codex"]);
    assert!(h.query_by_label("How to install Claude").is_none());
    h.ctx.all_styles_mut(|style| style.interaction.tooltip_delay = 0.0);
    h.get_by_label("How to install Codex").hover();
    h.run_steps(8);
    assert!(says(&h, "in your browser. Install it on build"), "the link's own tooltip, not the card's");
}

#[test]
fn a_click_on_a_card_asks_for_that_program_there() {
    for (name, preset) in NAMES.into_iter().zip([Preset::Claude, Preset::Codex, Preset::Gemini, Preset::Shell]) {
        let mut h = panel(Some("build"), Some(Look::Asks));
        click(&mut h, name);
        let Some(StartAsk(What::Start(_, choice))) = h.state().asked else {
            panic!("{name} asks for no tile");
        };
        assert_eq!((choice.preset, choice.place, choice.resumes), (preset, Place::There, false));
        let far = &h.state().page.picks.far;
        assert_eq!((far.host.as_str(), far.name.as_str()), ("build", format!("{name} on build").as_str()));
    }
}

#[test]
fn a_host_that_looks_like_an_option_starts_nothing_and_says_why() {
    let h = panel(Some("-oProxyCommand=x"), None);
    assert_eq!(off(&h), NAMES);
    assert!(says(&h, "starts with none of"));
    assert!(h.get_by_label("Look again there").accesskit_node().is_disabled());
}

#[test]
fn a_reader_of_the_screen_hears_what_the_list_of_hosts_is() {
    let mut h = Harness::builder().with_context_setup(ve_theme::setup).build_ui_state(
        |ui, page: &mut StartPage| {
            page.far_ui(ui);
        },
        StartPage { is_known: true, ..StartPage::default() },
    );
    h.run_steps(2);
    assert_eq!(h.get_by_label("Hosts of ssh").accesskit_node().role(), egui::accesskit::Role::ComboBox);
}

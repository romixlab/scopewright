//! What is on its way in: the names a file may keep, and the cards that ask.

use crate::bench::api;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use sw_api::sw_data_api::ImportAsOwned;
use sw_data::disk::Weighs;
use sw_data_ui::{DataWish, PileAnswer, SizeAnswer, Weighed, kept_as_it_is, pile_ui, size_ui};
use ww_si::Bytes;

const GIB: u64 = 1 << 30;

/// What is `size` GiB large, with `free` GiB on the drive; both limits are at 10 GiB.
fn weighs(size: u64, free: u64) -> Weighs {
    Weighs {
        size: Bytes::new(size * GIB),
        free: Some(Bytes::new(free * GIB)),
        ask_above: Bytes::new(10 * GIB),
        keep_free: Bytes::new(10 * GIB),
    }
}

/// The card that `draw` shows, with its last answer.
fn card<T: 'static>(mut draw: impl FnMut(&egui::Context) -> Option<T> + 'static) -> Harness<'static, Option<T>> {
    let (_api, manual) = api();
    let ui = move |answer: &mut Option<T>, ui: &mut egui::Ui| {
        if let Some(came) = draw(ui.ctx()) {
            *answer = Some(came);
        }
    };
    let mut h = sw_ui_testkit::settled(crate::bench::PAGE, manual, ui, None);
    ve_theme::setup(&h.ctx);
    h.run_steps(6);
    h
}

fn click<T>(h: &mut Harness<'_, Option<T>>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(4);
}

fn is_off<T>(h: &Harness<'_, Option<T>>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

#[test]
fn a_file_is_kept_by_its_own_name_unless_that_leads_elsewhere_or_hides_its_end() {
    let kept = kept_as_it_is("setup photo.jpg").expect("a good name");
    assert_eq!(kept.path.0.as_str(), "files/setup photo.jpg");
    assert!(matches!(kept.becomes, ImportAsOwned::File) && !kept.replace);
    let refused = kept_as_it_is("gpj.\u{202e}exe").expect_err("it hides its end");
    assert!(refused.ends_with("the name holds U+202E, which is not seen"), "{refused}");
    for name in ["", "..", "a/b"] {
        assert!(kept_as_it_is(name).is_err(), "{name:?}");
    }
}

#[test]
fn a_large_file_is_asked_for_with_its_size_and_what_is_left() {
    let large = weighs(12, 40);
    let mut h = card(move |ctx| size_ui(ctx, "video.mkv", &large));
    h.get_by_label("Take video.mkv in?");
    h.get_by_label("It takes 12.00 GiB. Above 10.00 GiB the app asks first.");
    h.get_by_label("It leaves 28.00 GiB free on the drive.");
    click(&mut h, "Take it in");
    assert_eq!(*h.state(), Some(SizeAnswer::TakeIn));
}

#[test]
fn a_file_that_takes_from_the_room_kept_free_says_so_and_escape_goes_back() {
    let fills = weighs(1, 5);
    let mut h = card(move |ctx| size_ui(ctx, "run.csv", &fills));
    h.get_by_label("It takes 1.00 GiB.");
    h.get_by_label("It leaves 4.00 GiB free on the drive, less than the 10.00 GiB that are kept free.");
    h.key_press(egui::Key::Escape);
    h.run_steps(4);
    assert_eq!(*h.state(), Some(SizeAnswer::Back));
}

#[test]
fn a_file_that_does_not_fit_says_what_the_drive_lacks_and_is_not_taken_in() {
    let short = weighs(12, 9);
    let h = card(move |ctx| size_ui(ctx, "video.mkv", &short));
    h.get_by_label("The drive lacks 3.00 GiB for it. Free that much first.");
    assert!(is_off(&h, "Take it in"));
}

/// Several files stand on one card: every name can be seen, and each answer is one click.
#[test]
fn several_files_are_asked_for_once() {
    let names: Vec<String> = (1..=8).map(|number| format!("photo {number}.jpg")).collect();
    let mut h = card(move |ctx| pile_ui(ctx, &names, &Weighed::Is(weighs(1, 40))));
    h.get_by_label("8 files wait to be taken in");
    h.get_by_label("photo 6.jpg");
    assert!(h.query_by_label("photo 8.jpg").is_none(), "folded");
    h.get_by_label_contains("2 other files").click();
    h.run_steps(30);
    h.get_by_label("photo 8.jpg");
    for (label, means) in [
        ("Keep all as they are", PileAnswer::KeepAll),
        ("Import together", PileAnswer::Together),
        ("Look at each", PileAnswer::Look),
        ("Leave them out", PileAnswer::Leave),
    ] {
        click(&mut h, label);
        assert_eq!(*h.state(), Some(means), "{label}");
    }
}

#[test]
fn files_of_no_known_size_are_not_kept_at_once() {
    for weighed in [
        Weighed::Yet,
        Weighed::Failed("no thread is left".to_owned()),
        Weighed::Is(weighs(3, 2)),
    ] {
        let h = card(move |ctx| pile_ui(ctx, &["a.bin".to_owned()], &weighed));
        h.get_by_label("1 file waits to be taken in");
        assert!(is_off(&h, "Keep all as they are"));
        assert!(!is_off(&h, "Look at each"));
    }
}

/// The button and the keyboard ask the app for what the clipboard holds; a field with the keyboard keeps its own paste.
#[test]
fn a_paste_on_the_page_is_told_to_the_app() {
    let mut h = crate::bench::panel();
    h.event(egui::Event::Paste("a;b\n1;2\n".to_owned()));
    h.run_steps(1);
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Paste(Some("a;b\n1;2\n".to_owned()))));
    h.get_by_label("Paste").click();
    h.run_steps(8);
    assert_eq!(h.state_mut().take_wish(), Some(DataWish::Paste(None)));
    h.get_by_role(egui::accesskit::Role::TextInput).click();
    h.run_steps(2);
    h.event(egui::Event::Paste("sweep".to_owned()));
    h.run_steps(1);
    assert_eq!(h.state_mut().take_wish(), None);
}

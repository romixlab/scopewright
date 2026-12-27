//! The line, the last and the saved transactions of the tile over the fake bus: what the commander's rows do, without a
//! row (I2C-4).

use crate::{BUS, Bench, CHIP, MONITOR, ROLE};
use egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT as _, Queryable as _};
use futures_lite::future::block_on;
use sw_api::sw_api_types::{RoleOwned, SourceRefOwned};
use sw_api::sw_library_api::{I2cListOwned, I2cTransactionKindOwned, I2cTransactionOwned};
use sw_fake_device::I2cStep;
use sw_i2c_ui::BusTile;
use sw_panel_testkit::until;
use sw_panels::PanelApi;
use sw_tree::Path;
use sw_tree::device::{self, Reached};
use ve_basics::calls::im_promise::{Runtime, Settings as PromiseSettings, Wake};
use wire_weaver::by_path::PathOp;
use ww_api::prelude::MaxLen;
use ww_i2c::I2cAddress;
use ww_si::Bytes;

/// The tile of [BUS], high enough for all its pieces, with its file read.
fn open(bench: &Bench) -> Harness<'static, BusTile> {
    let (runtime, manual) = Runtime::manual(Wake::None, PromiseSettings::default());
    let pins = PanelApi::on(&bench.commands, runtime.clone());
    let tile = BusTile::new(bench.api.clone().promises(runtime), pins, ROLE, BUS).expect("a bus");
    let mut h = sw_ui_testkit::settled(vec2(1000.0, 3000.0), manual, BusTile::ui, tile);
    ve_theme::setup(&h.ctx);
    until(&mut h, "the bus and its file", |h| h.state().bus().file().is_some());
    h
}

fn click(h: &mut Harness<'_, BusTile>, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
}

/// Types `text` in place of what the field `label` holds.
fn type_in(h: &mut Harness<'_, BusTile>, label: &str, text: &str) {
    h.get_by_label(label).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    h.get_by_label(label).type_text(text);
    h.run_steps(2);
}

fn shown(h: &Harness<'_, BusTile>, label: &str) -> String {
    h.get_by_label(label).accesskit_node().value().unwrap_or_default()
}

fn disabled(h: &Harness<'_, BusTile>, label: &str) -> bool {
    h.get_by_label(label).accesskit_node().is_disabled()
}

fn is_there(h: &Harness<'_, BusTile>, label: &str) -> bool {
    h.query_by_label(label).is_some()
}

/// Draws until something is labelled `label`.
fn until_there(h: &mut Harness<'_, BusTile>, label: &str) {
    until(h, label, |h| is_there(h, label));
}

/// Puts a read of `register` of the chip at `address` into the line.
fn register_read(h: &mut Harness<'_, BusTile>, address: &str, register: &str) {
    type_in(h, "Address of the transaction", address);
    type_in(h, "Bytes of the transaction", register);
}

fn send(h: &mut Harness<'_, BusTile>) {
    until(h, "a bus to send to", |h| !disabled(h, "Send"));
    click(h, "Send");
}

/// How many transactions the bus saw.
fn transfers(bench: &Bench) -> usize {
    let steps = bench.device.i2cs()[0].steps();
    steps.iter().filter(|step| matches!(step, I2cStep::Transfer(_))).count()
}

/// WHO_AM_I of [CHIP]: one byte of register `0x75`.
fn who_am_i() -> I2cTransactionOwned {
    let write = MaxLen::new(vec![0x75]).expect("one byte");
    I2cTransactionOwned {
        name: MaxLen::new("WHO_AM_I".to_owned()).expect("short"),
        addr: I2cAddress::seven(CHIP).expect("7-bit"),
        kind: I2cTransactionKindOwned::WriteRead { write, len: Bytes::new(1) },
    }
}

/// Sends [who_am_i] from outside the tile, as an agent or a script does: through the session's commands.
fn sent_by_another(bench: &Bench) {
    let (method, args) = sw_i2c::call(&who_am_i()).expect("a call");
    let api = bench.api.clone();
    let answer = block_on(async move {
        let reached = device::reach(api.clone(), ROLE.to_owned()).await.expect("reached");
        let Reached::Up { model: Some(model), .. } = reached else {
            panic!("no device with a model")
        };
        let bus = Path::parse(BUS, &model).expect("a bus").wire();
        let path = sw_i2c::method_path(&model, &bus, method).expect("an I2C bus");
        device::request(api, ROLE.to_owned(), path, PathOp::Call(args)).await
    });
    assert!(answer.is_ok(), "the device answers");
}

fn source() -> SourceRefOwned {
    SourceRefOwned {
        role: RoleOwned(MaxLen::new(ROLE.to_owned()).expect("short")),
        path: MaxLen::new(BUS.to_owned()).expect("short"),
    }
}

/// The list on this PC.
fn on_this_pc(bench: &Bench) -> Vec<I2cTransactionOwned> {
    let list = block_on(bench.api.library().i2c_list(&bench.api.cx(), source())).expect("read");
    list.transactions.into_inner()
}

#[test]
fn one_transaction_goes_out_without_a_row_and_stands_in_last() {
    let bench = Bench::new();
    let mut h = open(&bench);
    until_there(&mut h, "Nothing was sent yet.");
    assert!(disabled(&h, "Send"), "the line names no chip yet");
    register_read(&mut h, "0x68", "75");
    assert!(is_there(&h, "start, 0x68 write 75, start again, 0x68 read 1 byte, stop"), "in words");
    assert_eq!(transfers(&bench), 0, "nothing goes out before a click");
    send(&mut h);
    until_there(&mut h, "Answer: 71");
    until_there(&mut h, "Last 1: 0x68 W 75 R ×1");
    assert!(is_there(&h, "Answer of last 1: 71"));
    assert_eq!(transfers(&bench), 1);
}

#[test]
fn a_chip_that_is_not_there_answers_a_nack_on_its_address() {
    let bench = Bench::new();
    let mut h = open(&bench);
    register_read(&mut h, "0x50", "00");
    send(&mut h);
    until_there(&mut h, "Answer: NACK on the address");
    until_there(&mut h, "Answer of last 1: NACK on the address");
}

#[test]
fn a_write_changes_the_chip_and_has_no_length() {
    let bench = Bench::new();
    let mut h = open(&bench);
    register_read(&mut h, "0x68", "10 AB");
    click(&mut h, "write");
    assert!(disabled(&h, "Length of the transaction"), "a write reads nothing");
    send(&mut h);
    until_there(&mut h, "Answer: done");
    let registers = bench.device.i2cs()[0].registers(CHIP).expect("the chip");
    assert_eq!(registers[0x10], 0xAB, "the pointer from the first byte, the rest from there");
}

#[test]
fn what_the_bus_does_not_do_is_neither_sent_nor_saved() {
    let bench = Bench::new();
    let mut h = open(&bench);
    register_read(&mut h, "0x68", "75");
    until(&mut h, "the limits of the bus", |h| h.state().bus().capabilities().is_some());
    assert!(!disabled(&h, "Send"));
    for (address, bytes) in [("0x07", "75"), ("0x78", "75"), ("0x68", ""), ("0x68", "zz")] {
        type_in(&mut h, "Address of the transaction", address);
        if bytes.is_empty() {
            h.get_by_label("Bytes of the transaction").focus();
            h.run_steps(2);
            h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
            h.key_press(egui::Key::Backspace);
            h.run_steps(2);
        } else {
            type_in(&mut h, "Bytes of the transaction", bytes);
        }
        assert!(disabled(&h, "Send"), "{address} {bytes}");
        assert!(disabled(&h, "Save this one"), "{address} {bytes}");
    }
    // one byte more than any bus writes before a read
    register_read(&mut h, "0x68", &"00".repeat(65));
    assert!(disabled(&h, "Send"));
    assert_eq!(transfers(&bench), 0);
}

#[test]
fn the_address_follows_the_picked_chip() {
    let bench = Bench::new();
    let mut h = open(&bench);
    h.state_mut().bus_mut().pick(Some(MONITOR));
    h.run_steps(2);
    assert_eq!(shown(&h, "Address of the transaction"), "0x08");
    type_in(&mut h, "Address of the transaction", "0x68");
    h.run_steps(2);
    assert_eq!(shown(&h, "Address of the transaction"), "0x68", "what is typed stays until another chip is picked");
}

#[test]
fn a_bus_that_is_off_says_why_nothing_is_sent() {
    let bench = Bench::new();
    let bus = &bench.device.i2cs()[0];
    bus.start_off();
    bus.set_level(3_300);
    let mut h = open(&bench);
    register_read(&mut h, "0x68", "75");
    assert!(disabled(&h, "Send"));
    h.get_by_label("Send").hover();
    until_there(&mut h, "Off: The bus is off");
}

#[test]
fn last_shows_what_another_sent_and_a_click_sends_it_again() {
    let bench = Bench::new();
    let mut h = open(&bench);
    until_there(&mut h, "Nothing was sent yet.");
    sent_by_another(&bench);
    until_there(&mut h, "Last 1: 0x68 W 75 R ×1");
    until(&mut h, "a bus to send to", |h| !disabled(h, "Last 1: 0x68 W 75 R ×1"));
    click(&mut h, "Last 1: 0x68 W 75 R ×1");
    assert_eq!(shown(&h, "Address of the transaction"), "0x68", "it is in the line now");
    until_there(&mut h, "Answer: 71");
    until_there(&mut h, "Last 2: 0x68 W 75 R ×1");
    assert_eq!(transfers(&bench), 2);
}

#[test]
fn what_was_sent_before_the_tile_opened_is_in_last() {
    let bench = Bench::new();
    sent_by_another(&bench);
    let mut h = open(&bench);
    until_there(&mut h, "Last 1: 0x68 W 75 R ×1");
}

#[test]
fn a_saved_transaction_is_named_changed_and_there_in_the_next_tile() {
    let bench = Bench::new();
    let mut h = open(&bench);
    register_read(&mut h, "0x68", "75");
    click(&mut h, "Save this one");
    assert!(is_there(&h, "Saved 1: 0x68 W 75 R ×1"));
    type_in(&mut h, "Name of saved 1", "WHO_AM_I");
    assert!(disabled(&h, "Change saved 1"), "the line holds the same");
    type_in(&mut h, "Bytes of the transaction", "6B");
    click(&mut h, "Change saved 1");
    assert!(is_there(&h, "Saved 1: 0x68 W 6B R ×1"));
    assert_eq!(shown(&h, "Name of saved 1"), "WHO_AM_I", "the name stays");
    until(&mut h, "the file kept", |h| !h.state().bus().is_file_unkept());

    let mut again = open(&bench);
    assert_eq!(shown(&again, "Name of saved 1"), "WHO_AM_I");
    click(&mut again, "Saved 1: 0x68 W 6B R ×1");
    assert_eq!(shown(&again, "Bytes of the transaction"), "6B", "a click puts it into the line");
    assert_eq!(transfers(&bench), 0, "and sends nothing");
}

#[test]
fn a_removed_transaction_comes_back_as_it_was() {
    let bench = Bench::new();
    let mut h = open(&bench);
    assert!(disabled(&h, "Undo remove"), "nothing was removed");
    register_read(&mut h, "0x68", "75");
    click(&mut h, "Save this one");
    type_in(&mut h, "Name of saved 1", "WHO_AM_I");
    click(&mut h, "Remove saved 1");
    assert!(!is_there(&h, "Name of saved 1"));
    click(&mut h, "Undo remove");
    assert_eq!(shown(&h, "Name of saved 1"), "WHO_AM_I");
    assert!(is_there(&h, "Saved 1: 0x68 W 75 R ×1"));
}

#[test]
fn a_list_on_this_pc_is_brought_into_the_project_and_stays() {
    let bench = Bench::new();
    let transactions = MaxLen::new(vec![who_am_i()]).expect("one");
    block_on(bench.api.library().save_i2c_list(&bench.api.cx(), source(), I2cListOwned { transactions })).expect("saved");
    let mut h = open(&bench);
    until_there(&mut h, "On this PC 1: 0x68 W 75 R ×1");
    click(&mut h, "Bring into the project");
    assert_eq!(shown(&h, "Name of saved 1"), "WHO_AM_I");
    assert!(disabled(&h, "Bring into the project"), "the project has all of them");
    assert_eq!(on_this_pc(&bench), [who_am_i()], "it stays on this PC");
}

#[test]
fn the_projects_list_is_kept_on_this_pc_and_removed_there() {
    let bench = Bench::new();
    let mut h = open(&bench);
    until_there(&mut h, "Nothing is kept on this PC for this bus.");
    register_read(&mut h, "0x68", "75");
    click(&mut h, "Save this one");
    click(&mut h, "Keep on this PC");
    until_there(&mut h, "On this PC 1: 0x68 W 75 R ×1");
    assert_eq!(on_this_pc(&bench).len(), 1);

    until(&mut h, "the save", |h| !disabled(h, "Remove 1 from this PC"));
    click(&mut h, "Remove 1 from this PC");
    until_there(&mut h, "Nothing is kept on this PC for this bus.");
    assert_eq!(on_this_pc(&bench), []);
    until(&mut h, "the save", |h| !disabled(h, "Undo remove on this PC"));
    click(&mut h, "Undo remove on this PC");
    until_there(&mut h, "On this PC 1: 0x68 W 75 R ×1");
}

#[test]
fn a_removal_that_was_not_saved_leaves_nothing_to_undo() {
    let bench = Bench::new();
    let other = I2cTransactionOwned { name: MaxLen::default(), ..who_am_i() };
    let transactions = MaxLen::new(vec![who_am_i(), other]).expect("two");
    block_on(bench.api.library().save_i2c_list(&bench.api.cx(), source(), I2cListOwned { transactions })).expect("saved");
    let mut h = open(&bench);
    until_there(&mut h, "On this PC 2: 0x68 W 75 R ×1");
    // a file where the folder of the lists was: no list can be written
    let lists = sw_paths::Folders::under(bench._root.path().to_owned()).i2c_lists();
    std::fs::remove_dir_all(&lists).expect("the test's own folder");
    std::fs::write(&lists, "").expect("a file in its place");

    click(&mut h, "Remove 1 from this PC");
    until(&mut h, "the refusal", |h| h.query_by_label_contains("The list on this PC: not saved").is_some());
    assert!(is_there(&h, "On this PC 2: 0x68 W 75 R ×1"), "both are still in the list");
    assert!(disabled(&h, "Undo remove on this PC"), "so there is nothing to put back");
}

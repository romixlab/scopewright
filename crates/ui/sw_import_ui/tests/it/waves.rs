//! The scopes of a simulation in the window of a file (FILE-38), as the app's own reader finds them.

use crate::file_window::{Held, answer, asked, click, is_off, is_on, offered, open_named, says, type_in, value, wish};
use core::ops::ControlFlow;
use egui_kittest::kittest::Queryable as _;
use eventfull_reader_api::{FileHeadOwned, FileInfoOwned};
use sw_data::import::{Importer, Looked, Offered, ReadAs, ReaderId};
use sw_import_ui::FileImportWish;
use sw_waves::VCD;

const NAME: &str = "adder.vcd";
/// A counter in a CPU, a clock beside it and a second CPU.
const FILE: &str = "$timescale 1 ns $end $scope module top $end $var wire 1 ! clk $end\n\
$scope module cpu $end $var wire 8 # pc $end $scope module alu $end $var wire 1 % carry $end $upscope $end $upscope $end\n\
$scope module dma $end $var wire 1 & busy $end $upscope $end $upscope $end $enddefinitions $end\n#0\n1!\n#5\n";

fn reader() -> ReaderId {
    ReaderId { module: sw_readers::MODULE.to_owned(), reader: VCD.to_owned() }
}

/// The app's own reader of such files, as the window is offered it.
fn offer() -> Offered {
    let in_use = sw_modules::InUse::own();
    let file = FileInfoOwned { name: NAME.to_owned(), size: FILE.len() as u64 };
    let head = FileHeadOwned { file, head: FILE.as_bytes().to_vec() };
    let offers = Importer::in_place().offers(&in_use.readers, &head, &|| ControlFlow::Continue(()));
    let own = offers
        .expect("they answer")
        .readers
        .into_iter()
        .find(|offer| offer.id == reader())
        .expect("the reader takes it");
    offered(vec![own])
}

/// What the reader finds as the window asks for it.
fn look(read_as: &ReadAs) -> Looked {
    let mut file = Held(NAME, FILE.as_bytes().to_vec());
    Importer::in_place().look(&sw_modules::InUse::own().readers, &mut file, read_as).expect("signals")
}

#[test]
fn the_scopes_are_listed_and_a_pick_has_the_file_looked_at_again() {
    let mut h = open_named(NAME, offer());
    let first = asked(&mut h);
    answer(&mut h, Ok(look(&first)));
    assert!(says(&h, "The file has 4 signals") && says(&h, "They become 4 lanes"));
    assert!(h.query_by_label("As signals").is_some() && h.query_by_label("As a sound").is_none());
    assert!(is_on(&h, "All scopes") && !is_on(&h, "Take in top.cpu"));

    click(&mut h, "Take in top.cpu");
    let second = asked(&mut h);
    let looked = look(&second);
    answer(&mut h, Ok(look(&second)));
    assert!(says(&h, "They become 2 lanes"), "the program counter and the carry");
    assert!(is_on(&h, "Take in top.cpu") && !is_on(&h, "All scopes") && !is_on(&h, "Take in top.dma"));
    assert!(
        is_on(&h, "Take in top.cpu.alu") && is_off(&h, "Take in top.cpu.alu"),
        "it comes with the one around it"
    );

    click(&mut h, "Add the signals");
    let FileImportWish::TakeSound(taken) = wish(&mut h) else {
        panic!("the signals are not taken in")
    };
    assert_eq!((taken.read_as, taken.looked.found), (second, looked.found));
}

#[test]
fn all_scopes_come_back_and_a_name_finds_one() {
    let mut h = open_named(NAME, offer());
    let all = asked(&mut h);
    answer(&mut h, Ok(look(&all)));
    click(&mut h, "Take in top.dma");
    let one = asked(&mut h);
    assert_ne!(one, all);
    answer(&mut h, Ok(look(&one)));
    click(&mut h, "All scopes");
    assert_eq!(asked(&mut h), all, "it is as before");
    answer(&mut h, Ok(look(&all)));

    type_in(&mut h, "Find a scope", "alu");
    assert!(h.query_by_label("Take in top.cpu.alu").is_some() && h.query_by_label("Take in top.dma").is_none());
    assert_eq!(value(&h, "Find a scope"), "alu");
}

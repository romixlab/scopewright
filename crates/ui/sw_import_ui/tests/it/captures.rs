//! A capture of another logic analyzer in the window of a file (FILE-39), as the app's own reader finds it.

use crate::file_window::{Held, answer, asked, click, offered, open_named, says, wish};
use core::ops::ControlFlow;
use egui_kittest::kittest::Queryable as _;
use eventfull_reader_api::{FileHeadOwned, FileInfoOwned};
use sw_data::import::{Importer, Offered, ReaderId};
use sw_import_ui::FileImportWish;
use sw_readers::SALEAE;

const NAME: &str = "digital.csv";
/// Two channels, a sample each half a microsecond.
const FILE: &[u8] = include_bytes!("../../../../../fuzz/corpus/captures/digital_csv");

/// The app's own reader of such files, as the window is offered it.
fn offer(name: &str, bytes: &[u8]) -> Offered {
    let id = ReaderId { module: sw_readers::MODULE.to_owned(), reader: SALEAE.to_owned() };
    let in_use = sw_modules::InUse::own();
    let file = FileInfoOwned { name: name.to_owned(), size: bytes.len() as u64 };
    let head = FileHeadOwned { file, head: bytes.to_vec() };
    let offers = Importer::in_place().offers(&in_use.readers, &head, &|| ControlFlow::Continue(()));
    let own = offers.expect("they answer").readers.into_iter().find(|offer| offer.id == id);
    offered(vec![own.expect("the reader takes it")])
}

#[test]
fn an_export_shows_its_channels_and_is_taken_in_as_a_capture() {
    let mut h = open_named(NAME, offer(NAME, FILE));
    let read_as = asked(&mut h);
    let mut file = Held(NAME, FILE.to_vec());
    let looked = Importer::in_place().look(&sw_modules::InUse::own().readers, &mut file, &read_as);
    answer(&mut h, Ok(looked.expect("a capture")));
    assert!(says(&h, "The file is a capture of a logic analyzer"));
    assert!(says(&h, "2 digital channels, 3.5e-6 s, 2000000 samples a second"));
    assert!(h.query_by_label("As a capture").is_some() && h.query_by_label("As a sound").is_none());
    click(&mut h, "Add the capture");
    let FileImportWish::TakeSound(taken) = wish(&mut h) else {
        panic!("the capture is not taken in")
    };
    assert_eq!(taken.read_as, read_as);
}

//! The API of a serial port as its server reads it: the part served through local traits, and the model of the whole.

use crate::api::{ControlLines, SERIAL_PORT_API_BUNDLE};
use std::sync::{Arc, OnceLock};
use wire_weaver::shrink_wrap::UNib32;
use ww_api::prelude::*;
use ww_self::{ApiBundleOwned, ApiItemKindOwned};

/// The part of [SerialPortApi](crate::SerialPortApi) served through local traits: its first items, under the same ids. `ww_timebase::Clock` names
/// no local form, so the clock is served by hand.
#[ww_trait]
#[effect(read)]
pub trait ServedApi {
    /// The port.
    ww_impl!(uart: ww_uart::Uart);
    /// The control lines.
    ww_impl!(lines: ControlLines);
}

/// `ServedLocal`, the served part as a local trait, and `ControlLinesLocal`.
mod local {
    wire_weaver::ww_codegen!(crate::model::ServedApi, local_trait = "ServedLocal");
}
pub(crate) use local::{ControlLinesLocal, ServedLocal, ServedLocalByPath};

/// The path of the clock's `now` in the API: the only item of the clock a serial port serves.
pub(crate) fn clock_now() -> &'static [u32] {
    static PATH: OnceLock<Vec<u32>> = OnceLock::new();
    PATH.get_or_init(|| {
        let model = whole();
        let clock = model.root.items.iter().find(|item| item.ident == "clock").expect("the API has a clock");
        let level = clock.get_as_level(&model).expect("the clock is a level");
        let now = level.items.iter().find(|item| item.ident == "now").expect("a clock tells its time");
        vec![clock.id.0, now.id.0]
    })
}

/// The model of [SerialPortApi](crate::SerialPortApi), decoded once, without the items a serial port of a PC lacks: it
/// watches no link of two others, and its clock only tells the time.
pub(crate) fn model() -> Arc<ApiBundleOwned> {
    static API: OnceLock<Arc<ApiBundleOwned>> = OnceLock::new();
    API.get_or_init(|| {
        let mut model = whole();
        leave_out(&mut model, "uart", |item| item == "monitor");
        leave_out(&mut model, "clock", |item| item != "now");
        Arc::new(model)
    })
    .clone()
}

/// Marks the items of the root's `level` that `is_lacking` names as left out.
fn leave_out(model: &mut ApiBundleOwned, level: &str, is_lacking: impl Fn(&str) -> bool) {
    let at = model.root.items.iter().position(|item| item.ident == level).expect("a level of the API");
    let items = &model.root.items[at].get_as_level(model).expect("the item is a level").items;
    let lacking: Vec<UNib32> = items.iter().filter(|item| is_lacking(&item.ident)).map(|item| item.id).collect();
    if let ApiItemKindOwned::Trait { omitted, .. } = &mut model.root.items[at].kind {
        *omitted = Some(lacking);
    }
}

fn whole() -> ApiBundleOwned {
    let mut model = ApiBundleOwned::from_ww_bytes_owned(&SERIAL_PORT_API_BUNDLE).expect("the crate's own bundle decodes");
    ww_self::generics::prepare(&mut model).expect("the bundle's generics instantiate");
    model
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_served_part_has_the_ids_of_the_api() {
        let model = model();
        let names: Vec<(u32, &str)> = model.root.items.iter().map(|item| (item.id.0, item.ident.as_str())).collect();
        assert_eq!(names, [(0, "uart"), (1, "lines"), (2, "clock")], "ServedApi numbers its items from 0 in this order");
    }

    /// The items of `level` the model does not leave out.
    fn kept(level: &str) -> Vec<String> {
        let model = model();
        let level = model.root.items.iter().find(|item| item.ident == level).expect("a level");
        let ApiItemKindOwned::Trait { omitted: Some(omitted), .. } = &level.kind else {
            panic!("the level leaves items out");
        };
        let items = &level.get_as_level(&model).expect("a level").items;
        items.iter().filter(|item| !omitted.contains(&item.id)).map(|item| item.ident.to_string()).collect()
    }

    #[test]
    fn what_a_serial_port_lacks_is_left_out() {
        assert_eq!(kept("clock"), ["now"]);
        let uart = kept("uart");
        assert!(uart.contains(&"rx".to_owned()) && !uart.contains(&"monitor".to_owned()), "{uart:?}");
    }
}

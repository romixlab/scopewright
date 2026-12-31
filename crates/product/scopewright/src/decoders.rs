//! The decoders the app links: `sw_decode` lists them, the worker links the same crates.

inventory::submit!(sw_decode::Linked(&sw_decode_bq769x2::DECODER));
inventory::submit!(sw_decode::Linked(&sw_decode_i2c_lines::DECODER));
inventory::submit!(sw_decode::Linked(&sw_decode_net::DECODER));
inventory::submit!(sw_decode::Linked(&sw_decode_spi::DECODER));
inventory::submit!(sw_decode::Linked(&sw_decode_uart_lines::DECODER));
inventory::submit!(sw_decode::Linked(&sw_decode_usb_pd::DECODER));
inventory::submit!(sw_decode::LinkedFile(&sw_decode_dbc::DBC));

#[cfg(test)]
mod tests {
    use eventfull_field::find_stored;

    /// A run carries the definitions of the crate an output names (PLAT-77), so an output of a path the crate lacks would
    /// show with its name only. It is looked up as the views of a run do: some paths name no module, as `I2cCall`.
    #[test]
    fn every_output_of_a_decoder_is_a_type_the_run_carries() {
        for kind in sw_decode::decoders() {
            for output in kind.about.outputs.iter() {
                let item = &output.item;
                let krate = item.defined.unwrap_or_else(|| panic!("{}: {} is not defined", kind.about.id, item.krate));
                let types = ww_self::snapshot::decode(krate.bundle).expect("the bundle decodes");
                let found = find_stored(&types, &krate.version.make_owned(), &item.path);
                assert!(found.is_some(), "{}: {}::{}", kind.about.id, item.krate, item.path);
            }
        }
    }

    #[test]
    fn every_linked_decoder_starts_with_its_own_parameters() {
        let ids: Vec<_> = sw_decode::decoders().iter().map(|kind| kind.about.id.clone()).collect();
        assert_eq!(ids, ["bq769x2", "i2c", "net", "spi", "uart", "usb-pd"]);
        for kind in sw_decode::decoders() {
            assert!(kind.make(&kind.params().initial).is_ok(), "{}", kind.about.id);
        }
    }
}

//! The decoders the app links: `sw_decode` lists them, the worker links the same crates.

inventory::submit!(sw_decode::Linked(&sw_decode_bq769x2::DECODER));
inventory::submit!(sw_decode::Linked(&sw_decode_net::DECODER));
inventory::submit!(sw_decode::Linked(&sw_decode_usb_pd::DECODER));
inventory::submit!(sw_decode::LinkedFile(&sw_decode_dbc::DBC));

#[cfg(test)]
mod tests {
    use ww_self::inline::find_type;

    /// A run carries `sw_items`' definitions (PLAT-77), so an output of another crate, or of a path it lacks, would
    /// show with its name only.
    #[test]
    fn every_output_of_a_decoder_is_a_type_the_run_carries() {
        let items = ww_self::snapshot::decode(sw_items::definitions::SOURCE_BUNDLE).expect("the bundle decodes");
        let krate = sw_items::ITEMS_VERSION.make_owned();
        for kind in sw_decode::decoders() {
            for output in kind.about.outputs.iter() {
                let item = &output.item;
                assert!(find_type(&items, &krate, &item.path).is_some(), "{}: {}", kind.about.id, item.path);
            }
        }
    }

    #[test]
    fn every_linked_decoder_starts_with_its_own_parameters() {
        let ids: Vec<_> = sw_decode::decoders().iter().map(|kind| kind.about.id.clone()).collect();
        assert_eq!(ids, ["bq769x2", "net", "usb-pd"]);
        for kind in sw_decode::decoders() {
            assert!(kind.make(&kind.params().initial).is_ok(), "{}", kind.about.id);
        }
    }
}

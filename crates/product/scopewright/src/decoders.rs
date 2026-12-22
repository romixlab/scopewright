//! The decoders the app links: `sw_decode` lists them, the worker links the same crates.

inventory::submit!(sw_decode::Linked(&sw_decode_bq769x2::DECODER));
inventory::submit!(sw_decode::Linked(&sw_decode_usb_pd::DECODER));

#[cfg(test)]
mod tests {
    #[test]
    fn every_linked_decoder_starts_with_its_own_parameters() {
        let ids: Vec<_> = sw_decode::decoders().iter().map(|kind| kind.about.id).collect();
        assert_eq!(ids, ["bq769x2", "usb-pd"]);
        for kind in sw_decode::decoders() {
            assert!((kind.make)(&(kind.params)().initial).is_ok(), "{}", kind.about.id);
        }
    }
}

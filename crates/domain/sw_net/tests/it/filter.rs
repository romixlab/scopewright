//! Display filters: what passes, and what is refused where.

use crate::{DATAGRAM, frame};
use sw_net::{Filter, FilterError};

fn passes(filter: &str) -> bool {
    Filter::parse(filter).expect(filter).passes(&frame(&DATAGRAM))
}

#[test]
fn a_comparison_passes_by_the_field_and_by_the_name_it_shares() {
    for filter in [
        "",
        "udp",
        "udp.port == 53",
        "udp.port==5000",
        "udp.srcport > 0x35",
        "frame.number eq 3",
        "udp.port != 80",
        "ip.flags.df",
    ] {
        assert!(passes(filter), "{filter}");
    }
    for filter in [
        "tcp",
        "tcp.port == 53",
        "tcp.port != 53",
        "udp.port != 53",
        "udp.length < 12",
        "ip.flags.mf",
        "frame.len >= 47",
    ] {
        assert!(!passes(filter), "{filter}");
    }
}

#[test]
fn a_filter_that_does_not_run_says_why_and_where() {
    let refused = |text: &str| Filter::parse(text).expect_err(text);
    for (text, place) in [("  udp.prot == 1", 2), ("udp.port == x", 12), ("udp == 1", 4), ("udp.port 53", 9)] {
        assert!(
            matches!(refused(text), FilterError::Wrong { at, .. } if at.get() == place),
            "{text}: {:?}",
            refused(text)
        );
    }
    for (text, place) in [("udp && tcp", 4), ("!udp", 0), ("ip.src == 192.0.2.1", 7), ("udp.port in {53}", 9)] {
        assert!(
            matches!(refused(text), FilterError::NotYet { at, .. } if at.get() == place),
            "{text}: {:?}",
            refused(text)
        );
    }
}

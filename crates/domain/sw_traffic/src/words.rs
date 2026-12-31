//! What is captured and where it goes, in the app's own words: a module's words stand beside them, never in their place.

use sw_os_traffic::{Ask, Reach, Source};

/// What the capture that `ask` asks for sees.
pub fn what(ask: &Ask) -> String {
    let card = |source: &Source| match source {
        Source::Card(name) => Some(name.as_str().to_owned()),
        Source::Usb(_) => None,
    };
    let bus = |source: &Source| match source {
        Source::Card(_) => None,
        Source::Usb(bus) => Some(*bus),
    };
    let cards: Vec<String> = ask.sources.iter().filter_map(card).collect();
    let buses: Vec<u16> = ask.sources.iter().filter_map(bus).collect();
    let mut parts = Vec::new();
    if !cards.is_empty() {
        let cards = listed(&cards);
        parts.push(match ask.reach {
            Reach::Own => format!("What all programs of this PC send and receive over {cards}."),
            Reach::All => {
                format!("What all programs of this PC send and receive over {cards}, and what other PCs send that reaches it.")
            }
        });
    }
    if buses.contains(&0) {
        parts.push("What every USB device of this PC sends and receives, each key pressed on a USB keyboard included.".to_owned());
    } else if !buses.is_empty() {
        let buses: Vec<String> = buses.iter().map(|bus| format!("USB bus {bus}")).collect();
        let buses = listed(&buses);
        parts.push(format!(
            "What the devices on {buses} send and receive, each key pressed on a keyboard there included."
        ));
    }
    parts.join(" ")
}

/// What a capture of the `sources` with these ids sees, `others` with the packets for other PCs; `None` for no source and for
/// ids that name none.
pub fn chosen(sources: &[String], others: bool) -> Option<String> {
    let mut ask = Ask::of_values(sources).ok().filter(|ask| !ask.sources.is_empty())?;
    if others {
        ask.reach = Reach::All;
    }
    Some(what(&ask))
}

/// Where the packets go that the program called `label` makes, one that `has_network` or not.
pub fn goes_to(label: &str, has_network: bool) -> String {
    let label = label.replace(|letter: char| letter.is_control() || letter == '"', " ");
    let kept = format!("The module \"{label}\" reads them. They go onto the tape of this project, and into its file once it is saved.");
    if has_network {
        format!("{kept} The module can open connections, so they may leave this PC.")
    } else {
        format!("{kept} The module has no access to the network.")
    }
}

/// The sources as one phrase: `a`, `a and b`, `a, b and c`.
fn listed(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [before @ .., last] => format!("{} and {last}", before.join(", ")),
    }
}

#[cfg(test)]
mod tests {
    use super::{goes_to, what};
    use sw_os_traffic::Ask;

    fn told(values: &[&str]) -> String {
        let values: Vec<String> = values.iter().map(|value| (*value).to_owned()).collect();
        what(&Ask::of_values(&values).expect("they are good"))
    }

    #[test]
    fn it_says_whose_traffic_is_seen() {
        assert_eq!(told(&["eth0"]), "What all programs of this PC send and receive over eth0.");
        assert_eq!(
            told(&["eth0", "wlan0", "reach:all"]),
            "What all programs of this PC send and receive over eth0 and wlan0, and what other PCs send that reaches it."
        );
        assert!(told(&["usb:1"]).contains("each key pressed"));
        assert!(told(&["usb:0", "usb:1"]).starts_with("What every USB device"));
    }

    #[test]
    fn a_module_with_a_network_is_told() {
        assert!(goes_to("Live \"traffic\"", false).starts_with("The module \"Live  traffic \" reads them."));
        assert!(goes_to("Live traffic", true).ends_with("may leave this PC."));
    }
}

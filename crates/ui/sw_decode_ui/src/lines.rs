//! The channels a decoder of lines reads: one for each line, chosen from the digital lanes. A channel called as the line is
//! chosen until the person takes another.

use crate::lanes::{Lane, Named};
use crate::model::source_text;
use egui::{Button, ComboBox, Role, Ui, WidgetInfo};
use std::collections::BTreeMap;
use sw_api::sw_api_types::SourceRefOwned;
use sw_api::sw_library_api::{DecoderDetailOwned, LineInfoOwned};
use ve_device::row;
use ve_theme::{Tip, Tone, UiExt as _};
use ww_si::Index;
use ww_si::units::Channel;

/// Why there is no channel to choose.
const NO_LANES: &str = "No digital lanes: capture with a logic analyzer first.";
/// What a line without a channel shows.
const UNCONNECTED: &str = "not connected";

/// A channel of a lane.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Pin {
    pub(crate) source: SourceRefOwned,
    /// Its place in the lane.
    pub(crate) channel: Index<Channel, u16>,
}

/// What a person chose, by the decoder's id and its line's name: a channel, or none for a line that stays empty.
pub(crate) type Wired = BTreeMap<(String, String), Option<Pin>>;

/// Draws a choice for each line of `decoder` among `lanes`, with what the session `refused` at its line. The channels
/// chosen, by the names of their lines; `changed` is set once the person chose one.
///
/// # Errors
///
/// Why the decoder cannot be attached with what is chosen.
pub(crate) fn show(
    ui: &mut Ui,
    (decoder, lanes): (&DecoderDetailOwned, &Result<Vec<Lane>, String>),
    wired: &mut Wired,
    (refused, changed): (Option<(&str, &str)>, &mut bool),
) -> Result<Vec<(String, Pin)>, String> {
    let (lanes, none) = match lanes {
        Ok(lanes) if lanes.is_empty() => (lanes.as_slice(), NO_LANES),
        Ok(lanes) => (lanes.as_slice(), ""),
        Err(why) => (&[][..], why.as_str()),
    };
    let offered = offered(&decoder.lines, lanes);
    let mut pins = Vec::new();
    for (line, offered) in decoder.lines.iter().zip(offered) {
        let name = line.name.as_str();
        let key = (decoder.info.id.as_str().to_owned(), name.to_owned());
        let mut pin = wired.get(&key).cloned().unwrap_or(offered);
        let of = (decoder.info.name.as_str(), line);
        if row(ui, name, |ui| pick(ui, of, (lanes, none), &mut pin)) {
            wired.insert(key, pin.clone());
            *changed = true;
        }
        if let Some((_, why)) = refused.filter(|(refused, _)| *refused == name) {
            ve_theme::props::notice(ui, Tone::Crit, why);
        }
        pins.push((line, pin));
    }
    if none.is_empty() {
        connected(pins, lanes)
    } else {
        Err(none.to_owned())
    }
}

/// The lines of `pins` that have a channel of `lanes`, by their names.
///
/// # Errors
///
/// The first line that lacks one, or that none has any.
fn connected(pins: Vec<(&LineInfoOwned, Option<Pin>)>, lanes: &[Lane]) -> Result<Vec<(String, Pin)>, String> {
    let mut connected = Vec::new();
    for (line, pin) in pins {
        let name = line.name.as_str();
        match pin {
            Some(pin) if channel_of(lanes, &pin).is_some() => connected.push((name.to_owned(), pin)),
            Some(_) => return Err(format!("The channel of {name} is gone: choose another.")),
            None if line.needed => return Err(format!("Choose a channel for {name} first.")),
            None => {}
        }
    }
    if connected.is_empty() {
        return Err("Choose a channel for one line at least.".to_owned());
    }
    Ok(connected)
}

/// The lane and the channel that `pin` is; `None` once the lane is gone or has fewer channels.
fn channel_of<'a>(lanes: &'a [Lane], pin: &Pin) -> Option<(&'a Lane, &'a Named)> {
    let lane = lanes.iter().find(|lane| lane.source == pin.source)?;
    lane.channels.get(usize::from(pin.channel.get())).map(|channel| (lane, channel))
}

/// Every channel of `lanes`.
fn pins(lanes: &[Lane]) -> impl Iterator<Item = (Pin, &Lane, &Named)> {
    lanes.iter().flat_map(|lane| {
        lane.channels.iter().zip(0_u16..).map(move |(channel, at)| {
            let pin = Pin { source: lane.source.clone(), channel: Index::new(at) };
            (pin, lane, channel)
        })
    })
}

fn is_called(channel: &Named, line: &LineInfoOwned) -> bool {
    channel.name.eq_ignore_ascii_case(line.name.as_str())
}

/// The channel each of `lines` starts with: the one of its name on the lane that has the most of them, the first of those.
/// All are of one lane, so they were recorded together.
fn offered(lines: &[LineInfoOwned], lanes: &[Lane]) -> Vec<Option<Pin>> {
    let on = |lane: &Lane| -> Vec<Option<Pin>> {
        let pin = |line: &LineInfoOwned| {
            pins(std::slice::from_ref(lane))
                .find(|(_, _, channel)| is_called(channel, line))
                .map(|(pin, ..)| pin)
        };
        lines.iter().map(pin).collect()
    };
    let named = |pins: &Vec<Option<Pin>>| pins.iter().flatten().count();
    // of equal ones `max_by_key` gives the last
    lanes.iter().rev().map(on).max_by_key(named).unwrap_or_else(|| vec![None; lines.len()])
}

/// A channel as the panel names it: `SCK, channel 1 of la0 logic:0-3`.
fn text_of(lane: &Lane, channel: &Named) -> String {
    let place = format!("channel {} of {}", channel.number.get(), source_text(&lane.source));
    if channel.name.is_empty() {
        place
    } else {
        format!("{}, {place}", channel.name)
    }
}

/// The choice of the channel that `line` of the decoder `name` reads. Whether the person chose one.
fn pick(ui: &mut Ui, (name, line): (&str, &LineInfoOwned), (lanes, none): (&[Lane], &str), pin: &mut Option<Pin>) -> bool {
    let before = pin.clone();
    let text = match &before {
        Some(pin) => match channel_of(lanes, pin) {
            Some((lane, channel)) => text_of(lane, channel),
            None => format!("channel of {} (gone)", source_text(&pin.source)),
        },
        None if line.needed => "choose a channel".to_owned(),
        None => UNCONNECTED.to_owned(),
    };
    let width = ui.available_width();
    let combo = ComboBox::from_id_salt(line.name.as_str()).selected_text(text.as_str()).width(width).truncate();
    let response = combo.show_ui(ui, |ui| options(ui, line, (lanes, none), pin)).response;
    let label = format!("Channel of {} for {name}", line.name.as_str());
    response.widget_info(|| {
        let mut info = WidgetInfo::labeled(Role::ComboBox, response.enabled(), &label);
        info.current_text_value = Some(text.clone());
        info
    });
    let need = if line.needed {
        "The decoder needs this line."
    } else {
        "The decoder also works without this line."
    };
    Tip::new(line.name.as_str()).text(format!("{} {need}", line.description.as_str())).show(response);
    *pin != before
}

/// The channels of the open list, those called as `line` first.
fn options(ui: &mut Ui, line: &LineInfoOwned, (lanes, none): (&[Lane], &str), pin: &mut Option<Pin>) {
    if !none.is_empty() {
        ui.muted_label(none);
    }
    let off = line.needed.then_some("The decoder cannot do without this line.");
    let option = ui.add_enabled(off.is_none(), Button::selectable(pin.is_none(), UNCONNECTED));
    let tip = Tip::new("Not connected").text("The line stays empty.").off_because(off);
    if tip.show(option).clicked() {
        *pin = None;
    }
    let (same, others): (Vec<_>, Vec<_>) = pins(lanes).partition(|(_, _, channel)| is_called(channel, line));
    for (offered, lane, channel) in same.into_iter().chain(others) {
        let text = text_of(lane, channel);
        let option = ui.selectable_label(pin.as_ref() == Some(&offered), text.as_str());
        if Tip::new(text).text("A channel of a digital lane of this session.").show(option).clicked() {
            *pin = Some(offered);
        }
    }
}

/// The line among `wired` that the session's refusal `why` speaks of: by its name, or by the channel it was given.
pub(crate) fn refused_line<'a>(why: &str, wired: &'a [(String, Pin)]) -> Option<&'a str> {
    let words: Vec<&str> = why.split_whitespace().map(|word| word.trim_matches(|c: char| ",.:;".contains(c))).collect();
    let speaks_of = |what: &str, name: &str| words.windows(2).any(|pair| pair == [what, name]);
    let by_name = wired.iter().find(|(line, _)| speaks_of("line", line));
    let by_channel = || wired.iter().find(|(_, pin)| speaks_of("channel", &pin.channel.get().to_string()));
    by_name.or_else(by_channel).map(|(line, _)| line.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_decode::WireError;
    use ww_api::prelude::MaxLen;
    use ww_si::Count;

    fn line(name: &str) -> LineInfoOwned {
        LineInfoOwned {
            name: MaxLen::new(name.to_owned()).expect("short"),
            description: MaxLen::new(String::new()).expect("short"),
            needed: false,
        }
    }

    fn lane(path: &str, names: &[&str]) -> Lane {
        let named = |(name, at): (&&str, u16)| Named { number: Index::new(at), name: (*name).to_owned() };
        Lane {
            source: sw_panels::bus_source("la0", path).expect("short"),
            channels: names.iter().zip(0..).map(named).collect(),
        }
    }

    fn places(offered: &[Option<Pin>]) -> Vec<Option<(&str, u16)>> {
        offered
            .iter()
            .map(|pin| pin.as_ref().map(|pin| (pin.source.path.as_str(), pin.channel.get())))
            .collect()
    }

    #[test]
    fn lines_start_with_the_channels_of_their_names_on_one_lane() {
        let lines = [line("cs"), line("sck"), line("mosi")];
        let lanes = [
            lane("logic:4,5", &["CS", ""]),
            lane("logic:0-2", &["MOSI", "other", "Sck"]),
            lane("logic:6,7", &["sck", "mosi"]),
        ];
        let expected = [None, Some(("logic:0-2", 2)), Some(("logic:0-2", 0))];
        assert_eq!(places(&offered(&lines, &lanes)), expected, "the first of the two lanes with two of them");
        assert_eq!(places(&offered(&lines, &[])), [None; 3]);
    }

    #[test]
    fn a_channel_without_a_name_goes_by_its_number() {
        let lane = lane("logic:0-1", &["SCK", ""]);
        let texts: Vec<_> = lane.channels.iter().map(|channel| text_of(&lane, channel)).collect();
        assert_eq!(texts, ["SCK, channel 0 of la0 logic:0-1", "channel 1 of la0 logic:0-1"]);
    }

    #[test]
    fn a_decoder_is_ready_once_each_needed_line_has_a_channel() {
        let lanes = [lane("logic:0-1", &["", ""])];
        let pin = |channel| Pin { source: lanes[0].source.clone(), channel: Index::new(channel) };
        let (cs, sck) = (line("cs"), LineInfoOwned { needed: true, ..line("sck") });
        let ready = connected(vec![(&cs, None), (&sck, Some(pin(1)))], &lanes);
        assert_eq!(ready, Ok(vec![("sck".to_owned(), pin(1))]));
        let why = |pins| connected(pins, &lanes).expect_err("it is not ready");
        assert_eq!(why(vec![(&cs, Some(pin(0))), (&sck, None)]), "Choose a channel for sck first.");
        assert_eq!(why(vec![(&sck, Some(pin(2)))]), "The channel of sck is gone: choose another.");
        assert_eq!(why(vec![(&cs, None)]), "Choose a channel for one line at least.");
    }

    #[test]
    fn a_refusal_is_placed_at_the_line_it_names() {
        let pin = |channel| Pin {
            source: sw_panels::bus_source("la0", "logic:0-3").expect("short"),
            channel: Index::new(channel),
        };
        let wired = [("c".to_owned(), pin(1)), ("cs".to_owned(), pin(9))];
        let of = |error: WireError| refused_line(&error.to_string(), &wired);
        assert_eq!(of(WireError::NoSuchLine { name: "cs".to_owned() }), Some("cs"));
        assert_eq!(of(WireError::Twice { line: "c".to_owned() }), Some("c"));
        let no_channel = WireError::NoChannel { channel: Index::new(9), channels: Count::new(4) };
        assert_eq!(of(no_channel), Some("cs"));
        assert_eq!(of(WireError::OnlyLines), None);
    }
}

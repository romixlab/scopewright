//! The messages of the source and the device since the device came, as they were on the wire.

use egui::{Color32, Label, RichText, ScrollArea, Ui};
use exact_units::units::Second as SecondUnit;
use exact_units::{Prefix, Unit as _};
use portwright_api::{CcPolarity, PdEventOwned, PdSop, PdState, PdTxOutcome};
use sw_device_panels::DevicePanel;
use sw_portwright::pd::{Entry, Message, Pd, PdKind, kind_of};
use ve_device::{Kind, Number, Section, State, row_with, sign};
use ve_theme::Tokens;
use ww_si::{Millis, Second};

/// The height of the list; more messages scroll.
const LIST: f32 = 190.0;
/// The room of a message's time.
const TIME: f32 = 62.0;
/// From this time on, a message's time is written in seconds.
const IN_SECONDS_FROM: Millis<u32> = Millis::new(1_000);

/// The list of the messages, the newest at the end.
pub(super) fn section(ui: &mut Ui, device: &DevicePanel<Pd>) {
    let log = &device.model().log;
    let empty = none_yet(device.model());
    let fact = match empty {
        Some(_) => "",
        None if log.has_arrival() => "since the device came",
        None => "since this panel opened",
    };
    Section::new(sign::LOG, "Messages").fact(fact).show(ui, |ui| {
        if let Some(why) = device.missing("pd_log") {
            ui.weak(why);
            return;
        }
        if let Some(why) = empty {
            // a state that cannot be read never comes
            ui.weak(device.missing("plug.pd.state").unwrap_or(why));
            return;
        }
        if log.is_cut() {
            ui.weak("The oldest messages are gone: there were too many.");
        }
        let inks = Inks::of(ui, &device.state());
        ScrollArea::vertical()
            .max_height(LIST)
            .auto_shrink([false, true])
            .stick_to_bottom(true)
            .show(ui, |ui| {
                for entry in log.entries() {
                    match entry {
                        Entry::Message(message) => row(ui, message, &inks),
                        Entry::Lost(items) => {
                            let text = format!("lost on the way from the dongle: {}", items.get());
                            line(ui, "", (text, inks.trouble));
                        }
                    }
                }
            });
    });
}

/// Why there is no message of a device; `None` when there are some.
fn none_yet(pd: &Pd) -> Option<&'static str> {
    match &pd.state {
        None => pd.log.is_empty().then_some("Waits for the first values."),
        Some(PdState::Off) => Some("The source is off."),
        Some(PdState::Unattached) => Some("Waits for a device on the plug."),
        Some(_) => pd.log.is_empty().then_some("No message since this panel opened."),
    }
}

/// The colours of the two directions and of what else happens; one grey while the device is away.
struct Inks {
    to_device: Color32,
    from_device: Color32,
    event: Color32,
    trouble: Color32,
}

impl Inks {
    fn of(ui: &Ui, state: &State) -> Self {
        let tokens = Tokens::of_ui(ui);
        let quiet = tokens.colors.text_muted;
        if *state != State::Ready {
            return Self {
                to_device: quiet,
                from_device: quiet,
                event: quiet,
                trouble: quiet,
            };
        }
        Self {
            to_device: Kind::Contract.color(&tokens),
            from_device: Kind::Current.color(&tokens),
            event: quiet,
            trouble: tokens.colors.crit,
        }
    }
}

/// One message: its time, where it went, and its bytes.
fn row(ui: &mut Ui, message: &Message, inks: &Inks) {
    let (ink, text) = match &message.event {
        PdEventOwned::Tx { sop, outcome, bytes } => {
            let (ink, how) = match outcome {
                PdTxOutcome::Sent => (inks.to_device, ""),
                PdTxOutcome::Discarded => (inks.trouble, ", not sent: the line was busy"),
                PdTxOutcome::HardReset => (inks.trouble, ", cut short by a reset"),
                _ => (inks.trouble, ", not sent"),
            };
            (ink, format!("to the {}{how}  {}", partner(*sop), named(bytes.as_slice())))
        }
        PdEventOwned::Rx { sop, bytes } => (inks.from_device, format!("from the {}  {}", partner(*sop), named(bytes.as_slice()))),
        PdEventOwned::RxDiscarded => (inks.trouble, "a damaged message was dropped".to_owned()),
        PdEventOwned::HardResetRx => (inks.trouble, format!("from the device  {}", PdKind::HardReset.name())),
        PdEventOwned::HardResetTx => (inks.trouble, format!("to the device  {}", PdKind::HardReset.name())),
        event => (inks.event, happened(event)),
    };
    line(ui, &time(message), (text, ink));
}

/// One line of the list: `when`, and the text in its colour.
fn line(ui: &mut Ui, when: &str, (text, ink): (String, Color32)) {
    row_with(ui, when, TIME, |ui| {
        ui.add(Label::new(RichText::new(text).monospace().color(ink)).truncate());
    });
}

/// What happened on the plug besides messages.
fn happened(event: &PdEventOwned) -> String {
    match event {
        PdEventOwned::Attached { cc: CcPolarity::Cc1 } => "device found on CC1".to_owned(),
        PdEventOwned::Attached { cc: CcPolarity::Cc2 } => "device found on CC2".to_owned(),
        PdEventOwned::Attached { .. } => "device found".to_owned(),
        PdEventOwned::Detached => "device unplugged".to_owned(),
        PdEventOwned::Vbus { on: true } => "VBUS on".to_owned(),
        PdEventOwned::Vbus { on: false } => "VBUS off".to_owned(),
        PdEventOwned::CableResetRx => format!("from the device  {}", PdKind::CableReset.name()),
        _ => "an event this app does not know".to_owned(),
    }
}

/// Who a message is for or from: the chips in the cable have addresses of their own.
fn partner(sop: PdSop) -> &'static str {
    match sop {
        PdSop::Sop => "device",
        _ => "cable",
    }
}

/// The message of `bytes` by its name, then as it was on the wire: `Accept  A3 03`.
fn named(bytes: &[u8]) -> String {
    format!("{}  {}", kind_of(bytes).name(), hex(bytes))
}

/// `bytes` as they were on the wire: `A1 11`.
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02X}")).collect::<Vec<_>>().join(" ")
}

/// How long after the first message `message` came.
fn time(message: &Message) -> String {
    let since = message.since.as_ref().map(|since| since.to_f64());
    if since >= Some(Second::from(IN_SECONDS_FROM).to_f64()) {
        Number::of(since, SecondUnit::EXPR, Prefix::Unit, 3).to_string()
    } else {
        Number::of(since, SecondUnit::EXPR, Prefix::Milli, 1).to_string()
    }
}

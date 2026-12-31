//! What the page says of the signature beside a program (DATA-23), and the button that turns it off or on.

use sw_export_programs::{BySignature, Signature};
use ve_theme::{ActionButton, Tone, UiExt as _};

/// Why what the person allows by hand is off for a program that its signature allows.
pub(super) const BY_SIGNATURE: &str = "Its signature allows all of it. “Turn off” first, then answer for yourself";

/// What a click on the button of a signed program asks for.
#[derive(Clone, Copy)]
pub(super) enum Turned {
    Off,
    On,
}

/// Says who signed a program, and what follows from it; nothing of one without a signature.
pub(super) fn said(ui: &mut egui::Ui, signature: &Signature) {
    let (badge, tone, about, says) = match signature {
        Signature::None => return,
        Signature::Unfit(why) => (
            "Signature does not count",
            Tone::Warn,
            "The program is treated as one without a signature",
            format!("Do not take it for signed. The signature beside it does not count: {why}."),
        ),
        Signature::Fits(by) => (
            "Signed by Scopewright",
            if *by == BySignature::Used { Tone::Good } else { Tone::Neutral },
            "These very files are signed with the key that signs Scopewright itself",
            follows(*by).to_owned(),
        ),
    };
    ui.horizontal_wrapped(|ui| {
        ui.badge(badge, tone, about);
        ui.label(says);
    });
    if *signature == Signature::Fits(BySignature::Used) && !eventfull_module_host::closes_files() {
        ui.horizontal_wrapped(|ui| {
            ui.badge("Not protected", Tone::Warn, "Nothing on this system keeps the program out of your files");
            ui.label("This system cannot keep it out of your files: it can do whatever you can, as Scopewright itself.");
        });
    }
}

/// What follows from a signature that fits.
const fn follows(by: BySignature) -> &'static str {
    match by {
        BySignature::Used => "It is allowed by that, for all it does and asks for, and so are its later versions that are signed.",
        BySignature::Withdrawn => "Scopewright withdrew it since, so its signature allows nothing.",
        BySignature::Off => "You turned it off, so its signature allows nothing. You are asked about it as about any other program.",
        BySignature::Refused => {
            "What you answered about it before counts more, so its signature allows nothing. “Turn on” forgets those answers and \
             allows all it does and asks for."
        }
        BySignature::TooMuch => "It asks for something this version of Scopewright does not give, so its signature allows nothing.",
        BySignature::Unread => "What you turned off or allowed is not read, so its signature allows nothing. The notice above says why.",
    }
}

/// The button that turns a signed program off, or on again; none for one without a signature that fits.
pub(super) fn switch(ui: &mut egui::Ui, signature: &Signature) -> Option<Turned> {
    let Signature::Fits(by) = signature else { return None };
    let (label, about, off, turned) = match by {
        BySignature::Used => (
            "Turn off",
            "Not from its next start on, in every Scopewright of yours, and no later version either. You are asked about it then",
            None,
            Turned::Off,
        ),
        BySignature::Off | BySignature::Refused => (
            "Turn on",
            "Its signature allows it again: all it does and asks for, and its later versions that are signed",
            None,
            Turned::On,
        ),
        BySignature::Withdrawn | BySignature::TooMuch | BySignature::Unread => {
            ("Turn on", "Its signature allows it: all it does and asks for", Some(follows(*by)), Turned::On)
        }
    };
    let button = ActionButton::new(label, about).disabled_because(off);
    ui.add(button).clicked().then_some(turned)
}

//! The private send of a report: one address, one report on its way at a time, and how it ended, for the window, for the
//! command that waits and for the agent whose draft it was. `ve_report_ui` sends it, on a thread of its own.
//!
//! A browser page has none of it: the way is off there.

use eframe::egui;
use sw_api::sw_report_api::{DraftOutcome, ReportError, SendError as Why};
use sw_commands::ReportAnswer;
use sw_session_ui::Notice;
use ve_basics::Repainter;
use ve_report_ui::SendFailure;
use ve_theme::Tone;
use vhrd_report::{Address, Packed, SendError};

use super::out::{Heard, Leaving};
use super::own::Own;
use super::{Reports, Shown, With};

/// Where the app sends a report that the person lets leave privately.
pub(crate) const INBOX: &str = "https://report.vhrd.tech/1/report";

/// The status of a web server in front that gives up before the inbox does, which may still keep the report.
const UNAVAILABLE: u16 = 503;

/// Where reports go, and what wakes the app once one is there.
pub(super) struct Private {
    /// None until the app names it: a test's app sends nothing by itself.
    pub(super) to: Option<Address>,
    repainter: Repainter,
}

/// A report on its way, with the command that waits for its receipt.
pub(super) struct Sending {
    of: Box<Leaving>,
    heard: Heard,
}

impl Private {
    /// No address yet; `ctx` is the one to wake.
    pub(super) fn new(ctx: &egui::Context) -> Self {
        Self { to: None, repainter: Repainter::new(ctx.clone()) }
    }

    /// Sends `report` of `own` once. The person asked for it, by a click or by their own command, which `heard` answers.
    ///
    /// # Errors
    ///
    /// `heard` again with the reason, when nothing leaves.
    pub(super) fn send(&self, own: &mut Own, report: Packed, (of, heard): (Box<Leaving>, Heard)) -> Result<(), (ReportError, Heard)> {
        let Some(to) = &self.to else {
            return Err((ReportError::NoInbox, heard));
        };
        if own.is_on_its_way() {
            return Err((ReportError::NotNow, heard));
        }
        own.sending = Some(Sending { of, heard });
        own.draft.send(report, to.clone(), self.repainter.clone());
        Ok(())
    }
}

impl Reports {
    /// Takes how the sends ended. The window shows its own; for a report that is closed meanwhile `notices` tell.
    pub(super) fn finish_sends(&mut self, with: &With<'_>, notices: &mut Vec<Notice>) {
        if let Some(Shown::Own(own)) = &mut self.shown {
            settle(own, with);
        }
        for own in &mut self.put_away {
            // it stays among those put away: the window shows a receipt to copy, and a report that did not arrive
            match settle(own, with) {
                Some(Ok(receipt)) => {
                    let text = format!("Your report was sent. Receipt number {receipt}; Help, Report a bug shows it to copy");
                    notices.push(Notice::new(Tone::Good, text));
                }
                Some(Err(why)) => {
                    let text = format!("Your report has no receipt. {why} Help, Report a bug opens it again");
                    notices.push(Notice::new(Tone::Crit, text));
                }
                None => {}
            }
        }
    }
}

/// Takes how the send of `own` ended, once, and tells the command that waits and the session: the receipt, or why there
/// is none.
fn settle(own: &mut Own, with: &With<'_>) -> Option<Result<String, Why>> {
    let ended = own.draft.send_ended()?;
    let Sending { of, heard } = own.sending.take()?;
    let Leaving { id, said, .. } = *of;
    let ended = match ended {
        Ok(receipt) => {
            own.is_sent = true;
            Reports::became(Some(own), said, (id, DraftOutcome::Sent), with);
            Ok(receipt.as_str().to_owned())
        }
        Err(failure) => Err(why(&failure)),
    };
    let answer = match &ended {
        Ok(receipt) => Ok(ReportAnswer::Sent(receipt.clone())),
        Err(why) => Err(ReportError::NotSent { why: *why }),
    };
    // a caller gone meanwhile wants no answer
    let _unheard = heard.map(|heard| heard.send(answer));
    Some(ended)
}

/// What `failure` is for a caller of `reports.send`; the window says the same in words of its own.
fn why(failure: &SendFailure) -> Why {
    let error = match failure {
        SendFailure::Send(error) => error,
        SendFailure::NoThread(_) => return Why::NotStarted,
        SendFailure::Stopped => return Why::Unanswered,
    };
    match error {
        SendError::Offline(_) => Why::Offline,
        SendError::Silent(_) | SendError::Broken(_) => Why::Unanswered,
        SendError::Full { status: UNAVAILABLE } => Why::Unavailable,
        SendError::Full { .. } => Why::Full,
        SendError::TooLarge => Why::TooLarge,
        SendError::Redirected { .. } | SendError::Refused { .. } => Why::Refused,
        SendError::NoReceipt => Why::NoReceipt,
    }
}

#[cfg(test)]
mod tests {
    use super::{INBOX, SendError, SendFailure, UNAVAILABLE, Why, why};
    use vhrd_report::Address;

    #[test]
    fn the_inbox_is_an_address_over_https() {
        let address = Address::new(INBOX).expect("an address");
        assert_eq!(address.to_string(), INBOX);
        assert!(INBOX.starts_with("https://"), "plain HTTP is for tests on this machine");
    }

    #[test]
    fn what_may_have_arrived_is_told_apart_from_what_did_not() {
        let of = |error| why(&SendFailure::Send(error));
        assert_eq!(of(SendError::Full { status: UNAVAILABLE }), Why::Unavailable);
        assert_eq!(of(SendError::Full { status: 429 }), Why::Full);
        assert_eq!(of(SendError::Full { status: 507 }), Why::Full);
        assert_eq!(of(SendError::Redirected { status: 301 }), Why::Refused);
        assert_eq!(why(&SendFailure::Stopped), Why::Unanswered);
        for (why, may_be_there) in [
            (Why::Unanswered, true),
            (Why::Unavailable, true),
            (Why::Offline, false),
            (Why::Full, false),
            (Why::TooLarge, false),
        ] {
            let said = why.to_string();
            assert_eq!(said.contains("may have arrived"), may_be_there, "{said}");
        }
    }
}

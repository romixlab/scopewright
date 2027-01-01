//! What sharing leaves in the app's own log (PLAT-15): that a link began, ended or refused, by its number.
//!
//! Never a link, a key, a name or a path: a log goes into bug reports.

use crate::share::Phase;
use sw_share_api::ShareId;

/// Link `share` lives.
pub(crate) fn started(share: ShareId) {
    logweaver_marks::event!("share.started", share: u64 = u64::from(share.0));
}

/// Link `share` ended.
pub(crate) fn ended(share: ShareId, phase: Phase) {
    let why = if phase == Phase::Expired { "expired" } else { "ended" };
    logweaver_marks::event!("share.ended", share: u64 = u64::from(share.0), why: str = why);
}

/// Link `share` let a connection not in.
pub(crate) fn refused(share: ShareId, why: &'static str) {
    logweaver_marks::event!("share.refused", share: u64 = u64::from(share.0), why: str = why);
}

/// Something of a link failed at `step`, with an error of `kind`.
pub(crate) fn failed(step: &'static str, kind: std::io::ErrorKind) {
    logweaver_marks::event!(Level::Warn, "share.failed", step: str = step, kind: str = kind.to_string().as_str());
}

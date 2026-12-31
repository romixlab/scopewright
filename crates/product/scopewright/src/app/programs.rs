//! What the app does about the module programs of this PC (DATA-14): it starts their use, and tells the person once of each that
//! is in use by its signature (DATA-23).

use super::App;
use crate::updates::KeyTexts;
use std::ffi::OsString;

impl App {
    /// Uses the module programs of this PC. Those signed with the release or the backup key of `keys`, the build's own, need no
    /// question; a build without them asks about each. Those in the folders of `path`, the PATH of this process, are listed too
    /// (DATA-24). Called once, after the app is made.
    pub fn use_programs(&self, keys: Option<KeyTexts<'_>>, path: Option<OsString>) {
        if let Some(path) = path {
            self.session.commands().search_programs_on_path(path);
        }
        match crate::export_modules::start(self.session.commands(), keys) {
            Ok(None) => {}
            Ok(Some(warning)) => self.warn(warning),
            Err(error) => self.warn(format!("No export program is used: the system does not say where this app is: {error}")),
        }
    }

    /// Tells of the signed programs that came into use. Call it once per frame.
    pub(super) fn tell_signed_programs(&self) {
        for line in crate::export_modules::take_news(self.session.commands()) {
            self.tell(line);
        }
    }
}

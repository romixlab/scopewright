//! The places of moved parts on their way into the file of the panel.
//!
//! One step of the person is one write of the file, so one undo takes it back. Each write reads the file first: an edit
//! that somebody else made in the meantime stays.

use crate::arrange::Places;
use egui::Ui;
use std::collections::VecDeque;
use sw_api::Caller;
use sw_api::sw_api_types::DataPathOwned;
use sw_panel_files::file::READ_MAX;
use sw_panel_files::place::with_places;
use sw_panels::{Api, Failed, Started};
use ve_theme::Tone;
use ve_theme::props::notice;
use ww_si::Bytes;

/// The most steps that wait for the one that is written: a key held down makes some tens a second.
const WAITING_MAX: usize = 64;

/// What a write changed.
struct Written {
    before: String,
    after: String,
}

/// The steps of one panel that its file does not have yet.
pub(crate) struct Moves {
    api: Api,
    path: DataPathOwned,
    waiting: VecDeque<Places>,
    /// One at a time, so that the steps keep their order.
    sent: Started<Option<Written>>,
    /// The texts from before the writes that the tile has not seen yet, and the last text written.
    unseen: Option<(Vec<String>, String)>,
    failed: Option<String>,
}

impl Moves {
    /// None yet, for the file at `path`.
    pub(crate) fn new(api: Api, path: DataPathOwned) -> Self {
        Self {
            api,
            path,
            waiting: VecDeque::new(),
            sent: Started::with_max(1),
            unseen: None,
            failed: None,
        }
    }

    /// Writes `places` into the file after those asked before.
    pub(crate) fn ask(&mut self, places: Places) {
        self.failed = None;
        if self.waiting.len() >= WAITING_MAX {
            self.fail("the steps before it are not written yet");
            return;
        }
        self.waiting.push_back(places);
        self.go_on();
    }

    /// Takes what came since the last frame. `text` is what the tile has of the file, and `is_read` says that it looked at
    /// the file again since.
    pub(crate) fn poll(&mut self, text: Option<&str>, is_read: bool) {
        // a text from before a write is old, unless the file was read since: then an undo brought it back
        let is_old =
            |(before, after): &(Vec<String>, String)| text.is_some_and(|text| text != after && before.iter().any(|before| before == text));
        self.unseen.take_if(|unseen| is_read || !is_old(unseen));
        for ended in self.sent.poll() {
            match ended {
                Ok(Some(Written { before, after })) => {
                    let (mut all, _) = self.unseen.take().unwrap_or_default();
                    all.push(before);
                    self.unseen = Some((all, after));
                }
                Ok(None) => {}
                Err(why) => self.fail(&why.to_string()),
            }
        }
        self.unseen.take_if(|unseen| !is_old(unseen));
        self.go_on();
    }

    /// Whether the tile shows the file with every step in it.
    pub(crate) fn is_settled(&self) -> bool {
        self.waiting.is_empty() && self.sent.is_empty() && self.unseen.is_none()
    }

    /// Says why the last step is not in the file, if so.
    pub(crate) fn failed_ui(&self, ui: &mut Ui) {
        if let Some(why) = &self.failed {
            notice(ui, Tone::Crit, format!("The parts are back in their places: {}", sw_panels::shown(why)));
        }
    }

    /// Gives up the steps that wait: they stood on the one that failed.
    fn fail(&mut self, why: &str) {
        self.failed = Some(why.to_owned());
        self.waiting.clear();
    }

    fn go_on(&mut self) {
        if !self.sent.is_empty() {
            return;
        }
        let Some(places) = self.waiting.pop_front() else { return };
        let (api, path) = (&self.api, self.path.clone());
        let started = self.sent.start(|| sw_panels::spawn(api, "panel.arrange", move |api| write(api, path, places)));
        if let Err(full) = started {
            self.fail(&full.to_string());
        }
    }
}

/// Writes `places` into the file at `path`; `None` when they stand there already.
async fn write(api: Caller, path: DataPathOwned, places: Places) -> Result<Option<Written>, Failed> {
    let bytes = sw_panels::read_file(&api, &path, Bytes::new(u64::from(READ_MAX.get()))).await?;
    let bytes = bytes.ok_or_else(|| Failed::new("the file is gone"))?;
    let before = String::from_utf8(bytes).map_err(|why| Failed::new(why.to_string()))?;
    let after = with_places(&before, &places).map_err(|why| Failed::new(why.to_string()))?;
    if after == before {
        return Ok(None);
    }
    sw_panels::put_file(&api, &path, after.as_bytes(), true).await?;
    Ok(Some(Written { before, after }))
}

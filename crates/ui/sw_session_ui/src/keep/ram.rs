//! The session's RAM on the bottom bar while its data lies there (PLAT-39): how full its RAM limit is, what happens
//! there, when it is expected, and how much it dropped; its popover offers Save as and Spill.

use super::Keeper;
use super::model::Command;
use egui::Ui;
use sw_api::sw_session_api::{AtLimit, KeptOwned, StorageOwned};
use ve_basics::trim::bytes_text;
use ve_dash::Item;
use ve_theme::ActionButton;
use ww_si::Secs;
use ww_si::exact_units::format::{Decimals, Field, Held, SignPlace};
use ww_si::exact_units::units::Ratio;
use ww_si::exact_units::{Prefix, Unit as _};

/// The item of the session's RAM limit while its data lies in RAM.
pub const MEMORY: &str = "session.memory";

/// What Spill to disk does.
const SPILL_TIP: &str = "Move the session's data from RAM to the untitled folder; a recording goes on there, and nothing more leaves RAM";

/// A share in percent: whole, never negative.
const SHARE: Field = Field::live(Decimals::Places(0)).sign(SignPlace::WhenNegative).prefix(Prefix::Unit);

/// How full the RAM limit is, in whole percent.
fn share(storage: &StorageOwned) -> u64 {
    storage.in_memory.get().saturating_mul(100) / storage.memory_max.get().max(1)
}

/// How full the RAM limit is, as wide from 0 to 100: " 45%".
pub(super) fn share_text(storage: &StorageOwned) -> String {
    let mut held = Held::new();
    SHARE.range(&mut held, 0, 100, &Ratio::EXPR);
    format!("{}%", SHARE.show(&mut held, Some(share(storage)), &Ratio::EXPR).number())
}

/// What happens at the RAM limit, after "then": "the recording stops".
fn then_text(at_limit: AtLimit) -> &'static str {
    match at_limit {
        AtLimit::Stop => "the recording stops, nothing dropped",
        AtLimit::DropOldest => "the recording goes on and the oldest data leaves RAM",
        AtLimit::Unknown(_) => "the session does what this build does not know",
    }
}

/// The notices a read of the session's storage `now` brings after the read `was`: the RAM limit expected within
/// `session.memory_warn`, and the oldest data dropped, each once it began.
pub(super) fn limit_notices(was: &StorageOwned, now: &StorageOwned) -> Vec<String> {
    let forecast = match (was.full_in, now.full_in) {
        (None, Some(full_in)) => Some(forecast_text(now, full_in)),
        _ => None,
    };
    let dropping = (was.dropped.get() == 0 && now.dropped.get() > 0).then(|| dropping_text(now));
    [forecast, dropping].into_iter().flatten().collect()
}

/// What the notice says once the RAM limit is expected within `session.memory_warn`.
fn forecast_text(storage: &StorageOwned, full_in: Secs<u32>) -> String {
    format!(
        "The session reaches its RAM limit of {} in about {} at the rate of the last half minute; then {}. Save it, \
         or spill it to disk, from the bottom bar.",
        bytes_text(storage.memory_max.get()),
        ve_basics::countdown(0, i64::from(full_in.get())),
        then_text(storage.at_limit)
    )
}

/// What the notice says once the session begins to drop its oldest data.
fn dropping_text(storage: &StorageOwned) -> String {
    format!(
        "The session holds its RAM limit of {} (setting session.memory_max): its oldest data leaves RAM and reads as \
         holes (setting session.memory_full). Save it, or spill it to disk, from the bottom bar to keep the rest.",
        bytes_text(storage.memory_max.get())
    )
}

impl Keeper {
    /// The item of the session's RAM while its data lies there: what happens at the limit, when, or what it dropped;
    /// a click opens [Self::memory_ui].
    pub(super) fn memory_item(&self) -> Option<Item> {
        let shown = self.shown.as_ref()?;
        let storage = &shown.storage;
        if !matches!(storage.kept, KeptOwned::Memory) {
            return None;
        }
        let at_limit = match storage.at_limit {
            AtLimit::Stop => "stop",
            AtLimit::DropOldest => "drop oldest",
            AtLimit::Unknown(_) => "unknown",
        };
        let label = match (storage.full, storage.dropped.get(), storage.full_in) {
            (true, _, _) => "Stopped at limit".to_owned(),
            (false, dropped @ 1.., _) => format!("Dropped {}", bytes_text(dropped)),
            (false, 0, Some(secs)) => format!("Full in {}: {at_limit}", ve_basics::countdown(0, i64::from(secs.get()))),
            (false, 0, None) => format!("Limit: {at_limit}"),
        };
        Some(Item::popover(MEMORY, label).hover(memory_hover(storage)))
    }

    /// The popover of [Self::memory_item]: the RAM limit, what happens there and when, the path to save to, Save as
    /// and Spill.
    pub(super) fn memory_ui(&mut self, ui: &mut Ui) {
        let Some(storage) = self.shown.as_ref().map(|shown| shown.storage.clone()) else {
            ui.weak("The session is still being read.");
            return;
        };
        if !matches!(storage.kept, KeptOwned::Memory) {
            ui.weak("The session lies on disk now.");
            return;
        }
        ui.label(memory_hover(&storage));
        let busy = self.feed.commands_waiting() > 0;
        let busy = busy.then(|| "A command of the session still runs".to_owned());
        if self.way().in_page() {
            ui.horizontal(|ui| {
                self.page_save_as_ui(ui, busy);
                let why = Some("A browser page has no disk to move the data to".to_owned());
                ui.add(ActionButton::new("Spill to disk", SPILL_TIP).disabled_because(why));
            });
            return;
        }
        let blocked = self.path_ui(ui);
        let why = blocked.or_else(|| busy.clone());
        let tooltip = "Save the session to this path and go on there; a recording goes on into it";
        ui.horizontal(|ui| {
            if ui.add(ActionButton::new("Save as", tooltip).disabled_because(why)).clicked() {
                let path = self.path_to_save().unwrap_or_default();
                self.send(Command::SaveAs(path));
            }
            let nowhere = self.shown.as_ref().and_then(|shown| shown.suggested.as_ref().err()).map(|why| super::nowhere(why));
            let why = nowhere.or(busy);
            if ui.add(ActionButton::new("Spill to disk", SPILL_TIP).disabled_because(why)).clicked() {
                self.send(Command::Spill);
            }
        });
    }
}

/// The RAM item's tooltip: how full the limit is, what happens there and when, and what was dropped.
fn memory_hover(storage: &StorageOwned) -> String {
    let held = format!(
        "The session holds {} in RAM, {}% of its limit of {} (setting session.memory_max).",
        bytes_text(storage.in_memory.get()),
        share(storage),
        bytes_text(storage.memory_max.get())
    );
    let then = format!("At the limit {} (setting session.memory_full).", then_text(storage.at_limit));
    let when = match (storage.full, storage.full_in) {
        (true, _) => " It holds its limit: nothing more is recorded until it is saved, spilled or closed.".to_owned(),
        (false, Some(secs)) => format!(
            " At the rate of the last half minute it reaches the limit in about {}.",
            ve_basics::countdown(0, i64::from(secs.get()))
        ),
        (false, None) => String::new(),
    };
    let dropped = match storage.dropped.get() {
        0 => String::new(),
        dropped => format!(" {} of its oldest data left RAM and reads as holes.", bytes_text(dropped)),
    };
    format!("{held} {then}{when}{dropped}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::Count;

    const MIB: u64 = 1 << 20;

    fn storage(at_limit: AtLimit, in_memory: u64) -> StorageOwned {
        StorageOwned {
            kept: KeptOwned::Memory,
            bytes: Count::new(in_memory),
            in_memory: Count::new(in_memory),
            memory_max: Count::new(100 * MIB),
            full: false,
            compared: false,
            at_limit,
            dropped: Count::new(0),
            full_in: None,
            unwritten: None,
        }
    }

    #[test]
    fn the_share_is_as_wide_empty_as_full() {
        let text = |in_memory: u64| share_text(&storage(AtLimit::Stop, in_memory));
        assert_eq!(text(9 * MIB), "\u{2007}\u{2007}9%");
        assert_eq!(text(10 * MIB), "\u{2007}10%");
        assert_eq!(text(100 * MIB), "100%");
    }

    #[test]
    fn a_forecast_is_told_once_as_it_enters_the_warning_time() {
        let quiet = storage(AtLimit::Stop, 40 * MIB);
        let near = StorageOwned {
            full_in: Some(Secs::new(125)),
            ..storage(AtLimit::Stop, 45 * MIB)
        };
        let told = limit_notices(&quiet, &near);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("in about 2:05"), "{}", told[0]);
        assert!(told[0].contains("then the recording stops, nothing dropped"), "{}", told[0]);
        assert!(told[0].contains("100.0 MiB"), "{}", told[0]);
        let nearer = StorageOwned { full_in: Some(Secs::new(60)), ..near.clone() };
        assert!(limit_notices(&near, &nearer).is_empty(), "told once, not at each step");
        assert!(limit_notices(&nearer, &quiet).is_empty(), "a forecast gone tells nothing");
    }

    #[test]
    fn dropping_is_told_once_as_it_begins() {
        let near = StorageOwned {
            full_in: Some(Secs::new(30)),
            ..storage(AtLimit::DropOldest, 90 * MIB)
        };
        let told = limit_notices(&storage(AtLimit::DropOldest, 80 * MIB), &near);
        assert!(told[0].contains("then the recording goes on and the oldest data leaves RAM"), "{told:?}");
        let dropping = StorageOwned { dropped: Count::new(MIB), full_in: None, ..near.clone() };
        let told = limit_notices(&near, &dropping);
        assert_eq!(told.len(), 1, "{told:?}");
        assert!(told[0].contains("its oldest data leaves RAM and reads as holes"), "{}", told[0]);
        let more = StorageOwned { dropped: Count::new(2 * MIB), ..dropping.clone() };
        assert!(limit_notices(&dropping, &more).is_empty(), "told once");
    }

    #[test]
    fn the_hover_says_how_full_what_happens_and_what_was_dropped() {
        let held = StorageOwned {
            dropped: Count::new(3 * MIB),
            ..storage(AtLimit::DropOldest, 45 * MIB)
        };
        let text = memory_hover(&held);
        assert!(text.contains("45.0 MiB in RAM, 45% of its limit of 100.0 MiB"), "{text}");
        assert!(text.contains("the oldest data leaves RAM (setting session.memory_full)"), "{text}");
        assert!(text.contains("3.0 MiB of its oldest data left RAM"), "{text}");
    }
}

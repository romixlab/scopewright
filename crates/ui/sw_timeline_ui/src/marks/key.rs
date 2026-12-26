//! The key that places a marker, the app's setting `timeline.marker_key` (TL-377), given to the timelines of all windows.

use egui::{Context, Event, Key, Modifiers};
use sw_across::Across;
use sw_settings::{MarkerKey, TimelineSettings};

/// The key as last given; the default until one was.
#[derive(Default, PartialEq)]
struct Given(MarkerKey);

/// Places a marker by the key `settings` name, in every timeline. The window calls it each frame.
pub fn give_marker_key(ctx: &Context, settings: TimelineSettings) {
    Across::of(ctx).give(Given(settings.marker_key));
}

/// The key that places a marker now.
pub(super) fn key(ctx: &Context) -> MarkerKey {
    Across::of(ctx).show(ctx, |given: &mut Given| given.0)
}

/// Whether `key` was pressed in this frame, with nothing else held; the press is taken, and the letter it types.
pub(super) fn take(ctx: &Context, key: MarkerKey) -> bool {
    let letter = key.letter().to_string();
    let Some(wanted) = Key::from_name(&letter) else { return false };
    let held = Modifiers { shift: key.has_shift(), alt: key.has_alt(), ..Modifiers::NONE };
    ctx.input_mut(|input| {
        let is_press = |event: &Event| {
            matches!(event, Event::Key { key, pressed: true, repeat: false, modifiers, .. }
                if *key == wanted && modifiers.matches_exact(held))
        };
        if !input.events.iter().any(is_press) {
            return false;
        }
        let is_typed = |event: &Event| matches!(event, Event::Text(text) if text.eq_ignore_ascii_case(&letter));
        input.events.retain(|event| !is_press(event) && !is_typed(event));
        true
    })
}

#[cfg(test)]
mod tests {
    use eventfull_view::WIDGET_KEYS;
    use sw_settings::MarkerKey;

    /// A letter the timeline has a key on is refused as the marker's.
    #[test]
    fn no_letter_of_the_timelines_own_keys_places_a_marker() {
        for key in WIDGET_KEYS.iter().filter_map(|own| own.key) {
            let last = key.rsplit('+').next().unwrap_or(key);
            if last.len() == 1 {
                assert!(MarkerKey::try_from(last.to_owned()).is_err(), "{key} is the timeline's");
            }
        }
    }
}

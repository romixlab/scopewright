//! What a choice for an armed level counts as on a device that has `set_level` of `ww_lifecycle::LifecycleInfo` alone
//! (DEV-38). Newer firmware has a method for each part of a choice, each with its own effects: nothing is judged there, and
//! `set_level` counts as declared.
//!
//! The method declares `unprotect`, as it can let a level keep going without a host. A choice that stops the level is
//! none of that: it stores a ping time within the limit of the API's author, so it counts as `persist` alone and
//! follows the grants. A level that keeps going, a value this app does not know, and arguments that cannot be read
//! count as declared: a person alone may send them.

use sw_api_types::Effects;
use sw_tree::walk::trait_of;
use ww_self::ApiBundleOwned;

/// Where the method stands: its crate, its trait and its name.
const SET_LEVEL: (&str, &str, &str) = ("ww_lifecycle", "LifecycleInfo", "set_level");
/// Its argument that says what the level does once its holder is lost.
const WITHOUT_HOST: &str = "without_host";
/// The value of [WITHOUT_HOST] that brings the level to its safe state.
const STOPS: &str = "Stop";

/// What a call that declares `effects` counts as, `at` being its device's model and its path there, and `args` its
/// arguments as JSON.
pub(crate) fn judged<'a>(effects: Effects, at: Option<(&ApiBundleOwned, &[u32])>, args: impl FnOnce() -> Option<&'a str>) -> Effects {
    let is_safe = effects.contains(Effects::UNPROTECT) && at.is_some_and(|(model, path)| is_set_level(model, path)) && stops(args());
    if is_safe { without_unprotect(effects) } else { effects }
}

/// Whether `path` names the method [SET_LEVEL] in `model`, of a device without a method for each part of a choice.
fn is_set_level(model: &ApiBundleOwned, path: &[u32]) -> bool {
    let (krate, name, method) = SET_LEVEL;
    let Some(chain) = model.item_chain(path) else { return false };
    let [.., (level, _), (item, _)] = chain.as_slice() else {
        return false;
    };
    let is_of_trait = || {
        let level = level.get_as_level(model).ok()?;
        trait_of(level, model).ok()
    };
    let is_of_trait = item.ident == method && is_of_trait().is_some_and(|of| of.krate == krate && of.name == name);
    is_of_trait && path.split_last().is_some_and(|(_, level)| !sw_devices::chooses_apart(model, level))
}

/// Whether the arguments `args` say that the level stops without a host.
fn stops(args: Option<&str>) -> bool {
    let args = args.and_then(|args| serde_json::from_str::<serde_json::Value>(args).ok());
    args.is_some_and(|args| args.get(WITHOUT_HOST).and_then(|value| value.as_str()) == Some(STOPS))
}

/// `effects` but for `unprotect`; those of a later wire_weaver stay.
fn without_unprotect(effects: Effects) -> Effects {
    let named = Effects::NAMED.into_iter().map(|(effect, _)| effect);
    let kept = named.filter(|effect| *effect != Effects::UNPROTECT && effects.contains(*effect));
    kept.fold(effects.unknown(), Effects::union)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_level_that_stops_is_safe() {
        assert!(stops(Some(r#"{"level":[1,0],"time":500,"without_host":"Stop"}"#)));
        assert!(!stops(Some(r#"{"level":[1,0],"time":null,"without_host":"KeepGoing"}"#)));
        assert!(!stops(Some(r#"{"level":[1,0],"without_host":{"Unknown":7}}"#)), "of a later API");
        assert!(!stops(Some(r#"{"level":["Stop"],"time":null}"#)), "the word stands elsewhere");
        assert!(!stops(Some("(arguments not readable)")));
        assert!(!stops(None), "cut arguments say nothing");
    }

    #[test]
    fn the_other_effects_stay() {
        let declared = Effects::UNPROTECT | Effects::PERSIST | Effects::DESTRUCTIVE;
        assert_eq!(without_unprotect(declared), Effects::PERSIST | Effects::DESTRUCTIVE);
    }

    #[test]
    fn a_call_outside_a_known_model_counts_as_declared() {
        let declared = Effects::UNPROTECT | Effects::PERSIST;
        assert_eq!(judged(declared, None, || Some(r#"{"without_host":"Stop"}"#)), declared);
    }
}

//! A keep rule as the commands name it, and as the project keeps it.

use sw_api_types::TrackId;
use sw_items::keep_rule::{
    self, StoredKeepAroundOwned, StoredKeepDisk, StoredKeepFull, StoredKeepHung, StoredKeepItemsOwned, TrackKeepRuleOwned,
};
use sw_session_api::{KEEP_AROUND_MAX, KEEP_KIND_MAX, KeepAroundOwned, KeepDisk, KeepFull, KeepHung, KeepItemsOwned, KeepRuleOwned};
use ww_api::prelude::MaxLen;

const _: () = assert!(keep_rule::KEEP_AROUND_MAX == KEEP_AROUND_MAX, "a project keeps every kind a rule names");
const _: () = assert!(keep_rule::KEEP_KIND_MAX == KEEP_KIND_MAX, "a project keeps every name of a kind");

/// `rule` of `track` as the project keeps it.
pub(super) fn stored(track: TrackId, rule: KeepRuleOwned) -> TrackKeepRuleOwned {
    let around = |around: KeepAroundOwned| StoredKeepAroundOwned {
        items: match around.items {
            KeepItemsOwned::Errors => StoredKeepItemsOwned::Errors,
            KeepItemsOwned::Kind(kind) => StoredKeepItemsOwned::Kind(kind),
            KeepItemsOwned::Markers => StoredKeepItemsOwned::Markers,
            KeepItemsOwned::Warnings => StoredKeepItemsOwned::Warnings,
            KeepItemsOwned::Unknown(other) => StoredKeepItemsOwned::Unknown(other),
        },
        on: around.on,
        before: around.before,
        after: around.after,
    };
    TrackKeepRuleOwned {
        track,
        age: rule.age,
        bytes: rule.bytes,
        wait_max: rule.wait_max,
        kept_max: rule.kept_max,
        around: MaxLen::new(rule.around.into_inner().into_iter().map(around).collect()).expect("as many as before"),
        hung: match rule.hung {
            KeepHung::DropAndTell | KeepHung::Unknown(_) => StoredKeepHung::DropAndTell,
            KeepHung::StopRecording => StoredKeepHung::StopRecording,
        },
        full: match rule.full {
            KeepFull::KeepFirst | KeepFull::Unknown(_) => StoredKeepFull::KeepFirst,
            KeepFull::KeepNewest => StoredKeepFull::KeepNewest,
        },
        overview: rule.overview,
        disk: match rule.disk {
            KeepDisk::KeptWhileRecording | KeepDisk::Unknown(_) => StoredKeepDisk::KeptWhileRecording,
            KeepDisk::Nothing => StoredKeepDisk::Nothing,
            KeepDisk::Everything => StoredKeepDisk::Everything,
        },
    }
}

/// `rule`, which the project keeps, as the commands tell it.
pub(super) fn told(rule: &TrackKeepRuleOwned) -> KeepRuleOwned {
    let around = |around: &StoredKeepAroundOwned| KeepAroundOwned {
        items: match &around.items {
            StoredKeepItemsOwned::Errors => KeepItemsOwned::Errors,
            StoredKeepItemsOwned::Kind(kind) => KeepItemsOwned::Kind(kind.clone()),
            StoredKeepItemsOwned::Markers => KeepItemsOwned::Markers,
            StoredKeepItemsOwned::Warnings => KeepItemsOwned::Warnings,
            StoredKeepItemsOwned::Unknown(other) => KeepItemsOwned::Unknown(*other),
        },
        on: around.on,
        before: around.before,
        after: around.after,
    };
    KeepRuleOwned {
        age: rule.age,
        bytes: rule.bytes,
        wait_max: rule.wait_max,
        kept_max: rule.kept_max,
        around: MaxLen::new(rule.around.iter().map(around).collect()).expect("as many as before"),
        hung: match rule.hung {
            StoredKeepHung::DropAndTell | StoredKeepHung::Unknown(_) => KeepHung::DropAndTell,
            StoredKeepHung::StopRecording => KeepHung::StopRecording,
        },
        full: match rule.full {
            StoredKeepFull::KeepFirst | StoredKeepFull::Unknown(_) => KeepFull::KeepFirst,
            StoredKeepFull::KeepNewest => KeepFull::KeepNewest,
        },
        overview: rule.overview,
        disk: match rule.disk {
            StoredKeepDisk::KeptWhileRecording | StoredKeepDisk::Unknown(_) => KeepDisk::KeptWhileRecording,
            StoredKeepDisk::Nothing => KeepDisk::Nothing,
            StoredKeepDisk::Everything => KeepDisk::Everything,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ww_si::{Count, Nanos};

    #[test]
    fn a_rule_comes_back_from_the_project_as_it_was_set() {
        let around = |items| KeepAroundOwned {
            items,
            on: Some(TrackId(3)),
            before: Nanos::new(1),
            after: Nanos::new(2),
        };
        let kind = MaxLen::new("0x50".to_owned()).expect("short");
        let all = vec![
            around(KeepItemsOwned::Errors),
            around(KeepItemsOwned::Kind(kind)),
            around(KeepItemsOwned::Markers),
            around(KeepItemsOwned::Warnings),
        ];
        let rule = KeepRuleOwned {
            age: Some(Nanos::new(60)),
            bytes: Some(Count::new(5)),
            wait_max: Count::new(6),
            kept_max: Count::new(7),
            around: MaxLen::new(all).expect("four"),
            hung: KeepHung::StopRecording,
            full: KeepFull::KeepNewest,
            overview: false,
            disk: KeepDisk::Everything,
        };
        assert_eq!(told(&stored(TrackId(9), rule.clone())), rule);
    }

    /// A margin that the command takes is one the store takes.
    #[test]
    fn the_longest_margin_is_that_of_the_store() {
        let stores = sw_api_types::eventfull_core::KEEP_MARGIN_MAX.get();
        assert_eq!(u64::try_from(sw_session_api::KEEP_MARGIN_MAX.get()), Ok(stores));
    }
}

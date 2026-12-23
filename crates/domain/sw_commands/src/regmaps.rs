//! What `library` answers of the register maps the app has (DEC-2, I2C-3).

use sw_library_api::{LibraryError, REGISTERS_PAGE_MAX, RegisterInfoOwned, RegmapInfoOwned, RegmapPageOwned};
use sw_regmap::{MAPS, Register, RegisterMap};
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::{MaxLen, ShrinkWrapError};

// The edge of the crate map; the `as _` goes once code names the crate.
use sw_regmap as _;

/// The register maps, by their ids.
pub(crate) fn list() -> Result<Vec<RegmapInfoOwned>, CallError<LibraryError>> {
    MAPS.iter().map(|map| info(map)).collect()
}

/// The registers of the map `id` from the register `from` on, or from the first.
pub(crate) fn page(id: &str, from: Option<&str>) -> Result<RegmapPageOwned, CallError<LibraryError>> {
    let map = MAPS.iter().find(|map| map.id == id).ok_or(CallError::Api(LibraryError::UnknownRegmap))?;
    page_of(map, from, REGISTERS_PAGE_MAX)
}

/// At most `most` registers of `map`, from the register `from` on, or from the first.
fn page_of(map: &RegisterMap, from: Option<&str>, most: usize) -> Result<RegmapPageOwned, CallError<LibraryError>> {
    let mut rest = map
        .registers
        .iter()
        .skip_while(|register| from.is_some_and(|from| register.name != from))
        .peekable();
    if from.is_some() && rest.peek().is_none() {
        return Err(CallError::Api(LibraryError::UnknownRegister));
    }
    let registers: Vec<RegisterInfoOwned> = rest.by_ref().take(most).map(register_info).collect::<Result<_, _>>()?;
    Ok(RegmapPageOwned {
        map: info(map)?,
        registers: MaxLen::new(registers).map_err(too_long)?,
        next: rest.next().map(|register| text(register.name)).transpose()?,
    })
}

/// A map as the library lists it.
fn info(map: &RegisterMap) -> Result<RegmapInfoOwned, CallError<LibraryError>> {
    Ok(RegmapInfoOwned {
        id: text(map.id)?,
        chip: text(map.chip)?,
        description: text(map.description)?,
    })
}

/// A register as the library lists it.
fn register_info(register: &Register) -> Result<RegisterInfoOwned, CallError<LibraryError>> {
    Ok(RegisterInfoOwned {
        name: text(register.name)?,
        address: u64::from(register.address),
        description: text(register.description)?,
    })
}

/// A text of the map, which its limit in the library always holds.
fn text<const MAX: usize>(text: &str) -> Result<MaxLen<String, MAX>, CallError<LibraryError>> {
    MaxLen::new(text.to_owned()).map_err(too_long)
}

/// The error of a map the library has no room for.
fn too_long(error: ShrinkWrapError) -> CallError<LibraryError> {
    Error::internal(format!("a register map does not fit the library's limits: {error}")).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use sw_regmap::BQ769X2;

    #[test]
    fn the_maps_are_listed() {
        let maps = list().expect("the maps fit");
        let ids: Vec<&str> = maps.iter().map(|map| map.id.as_str()).collect();
        assert_eq!(ids, ["bq769x2"]);
    }

    #[test]
    fn a_map_is_served_from_its_first_register() {
        let page = page("bq769x2", None).expect("a map");
        assert_eq!(page.map.chip.as_str(), "TI BQ76952");
        assert_eq!(page.registers.len(), BQ769X2.registers.len());
        assert_eq!(page.registers[0].name.as_str(), "Control Status");
        assert!(page.next.is_none());
    }

    #[test]
    fn pages_follow_each_other_without_a_hole() {
        let mut names = Vec::new();
        let mut from = None;
        loop {
            let page = page_of(&BQ769X2, from.as_deref(), 10).expect("a page");
            names.extend(page.registers.iter().map(|register| register.name.as_str().to_owned()));
            from = page.next.map(MaxLen::into_inner);
            if from.is_none() {
                break;
            }
        }
        let all: Vec<&str> = BQ769X2.registers.iter().map(|register| register.name).collect();
        assert_eq!(names, all);
    }

    #[test]
    fn what_no_map_has_is_an_error() {
        assert!(matches!(page("ina228", None), Err(CallError::Api(LibraryError::UnknownRegmap))));
        assert!(matches!(page("bq769x2", Some("Coffee")), Err(CallError::Api(LibraryError::UnknownRegister))));
    }
}

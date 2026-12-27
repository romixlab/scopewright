//! What `library` answers of the register maps there are (DEC-2, I2C-3) and of the chips of usual addresses (I2C-4).
//!
//! A map is one of the app, or a file `files/regmaps/<name>.toml` of the caller's project or of this PC (I2C-5). Of two
//! with one id the project's goes before this PC's, and this PC's before the app's; within one place the first file by
//! its path. A file that is no map is left out, and the log says why. Files are read off the caller's thread.

use crate::host::{LibraryHost, LibrarySession};
use logweaver_marks::Text;
use std::collections::BTreeMap;
use std::sync::Arc;
use sw_actors::head;
use sw_api_types::{DataPathOwned, DataPlaceOwned, DataRefOwned};
use sw_capture::eventfull_store::Store;
use sw_data::files::Elsewhere;
use sw_data_api::{EntryQueryOwned, EntrySort};
use sw_library_api::{
    ChipCheckOwned, LibraryError, REGISTERS_PAGE_MAX, REGMAPS_MAX, RegisterAccess, RegisterFieldOwned, RegisterInfoOwned, RegisterOrder,
    RegisterValueOwned, RegmapInfoOwned, RegmapOrigin, RegmapPageOwned, UsualChipOwned,
};
use sw_regmap::addresses::{self, ADDRESS_MAX, ADDRESS_MIN};
use sw_regmap::{Access, AddressStep, AddressWidth, ByteOrder, ChipField, ChipMap, ChipRegister, ChipValue, MAPS, file};
use sw_session_host::host::blocking;
use wire_weaver::CallContext;
use wire_weaver::call::{CallError, Error};
use ww_api::prelude::{MaxLen, ShrinkWrapError};
use ww_si::{Bytes, Count};

/// What an answer about the maps is.
type Reply<T> = Result<T, CallError<LibraryError>>;

/// The name of the thread that reads map files.
const TASK: &str = "sw-regmaps";
/// Where the maps of a project, and of this PC, lie.
const FOLDER: &str = "files/regmaps";
/// The ending of a map file.
const ENDING: &str = ".toml";
/// Most paths looked at in the folder of one place.
const PATHS_MAX: usize = 1_024;
/// Longest path in a mark, in bytes: it shares a mark's 128 bytes of arguments with the reason.
const PATH_HEAD_MAX: usize = 44;
/// Longest reason in a mark, in bytes.
const WHY_HEAD_MAX: usize = 72;

/// The register maps, by their ids.
pub(crate) async fn list<H: LibraryHost>(process: &Arc<H>, cx: &CallContext) -> Reply<Vec<RegmapInfoOwned>> {
    let files = MapFiles::of(process, cx).await?;
    let session = process.session_of(cx)?;
    Ok(blocking(&**session.tasks(), TASK, move || listed(files.maps())).await??)
}

/// The registers of the map `id` from the register `from` on, or from the first.
pub(crate) async fn page<H: LibraryHost>(process: &Arc<H>, cx: &CallContext, id: String, from: Option<String>) -> Reply<RegmapPageOwned> {
    let (map, origin) = found(process, cx, id).await?;
    page_of((&map, origin), from.as_deref(), REGISTERS_PAGE_MAX)
}

/// The map `id` with all its registers.
///
/// # Errors
///
/// The caller has no session, and no map has that id.
pub async fn whole<H: LibraryHost>(process: &Arc<H>, cx: &CallContext, id: String) -> Reply<ChipMap> {
    Ok(found(process, cx, id).await?.0)
}

/// The map `id` as the caller of `cx` sees it, and whose it is.
async fn found<H: LibraryHost>(process: &Arc<H>, cx: &CallContext, id: String) -> Reply<(ChipMap, RegmapOrigin)> {
    let files = MapFiles::of(process, cx).await?;
    let session = process.session_of(cx)?;
    let work = move || {
        // `list` logs what does not read
        let mut maps = files.maps().filter_map(|(_, origin, map)| Some((map.ok()?, origin)));
        maps.find(|(map, _)| map.id == id.as_str()).or_else(|| in_app(&id))
    };
    let map = blocking(&**session.tasks(), TASK, work).await?;
    map.ok_or(CallError::Api(LibraryError::UnknownRegmap))
}

/// The map `id` of the app.
fn in_app(id: &str) -> Option<(ChipMap, RegmapOrigin)> {
    let &map = MAPS.iter().find(|map| map.id == id)?;
    Some((ChipMap::from(map), RegmapOrigin::App))
}

/// A file that was looked at: its path, whose it is, and its map or why it has none.
type Looked = (String, RegmapOrigin, Result<ChipMap, String>);

/// `files` and the maps of the app as the library lists them, by their ids.
fn listed(files: impl Iterator<Item = Looked>) -> Reply<Vec<RegmapInfoOwned>> {
    let mut maps = BTreeMap::new();
    for (path, origin, map) in files {
        let told = map.and_then(|map| info(&map, origin).map_err(|error| error.to_string()));
        match told {
            Err(why) => left_out(&path, &why),
            Ok(told) => match maps.get(told.id.as_str()) {
                None if maps.len() + MAPS.len() < REGMAPS_MAX => drop(maps.insert(told.id.to_string(), told)),
                None => left_out(&path, "there are as many maps as the library lists"),
                Some(RegmapInfoOwned { origin: first, .. }) if *first == origin => {
                    left_out(&path, "a file before it has a map of the same id");
                }
                Some(_) => {}
            },
        }
    }
    for &map in MAPS {
        if !maps.contains_key(map.id) {
            maps.insert(map.id.to_owned(), info(&ChipMap::from(map), RegmapOrigin::App)?);
        }
    }
    Ok(maps.into_values().collect())
}

/// Notes that the map file at `path` is not listed, because of `why`.
fn left_out(path: &str, why: &str) {
    logweaver_marks::warn!(
        name: "library.regmap_left_out",
        "the register map {path} is not listed: {why}",
        path: str = head(path.strip_prefix(FOLDER).unwrap_or(path), PATH_HEAD_MAX),
        why: str = head(why, WHY_HEAD_MAX)
    );
}

/// The map files a caller sees, to be read where the disk may be waited for.
struct MapFiles<H> {
    process: Arc<H>,
    store: Arc<Store>,
    on_pc: Vec<DataPathOwned>,
}

impl<H: LibraryHost> MapFiles<H> {
    async fn of(process: &Arc<H>, cx: &CallContext) -> Reply<Self> {
        let on_pc = on_pc(&**process, cx).await;
        let store = Arc::clone(process.session_of(cx)?.tapes().captures().store());
        Ok(Self { process: Arc::clone(process), store, on_pc })
    }

    /// Each file read when it is reached: those of the project, then those of this PC.
    fn maps(&self) -> impl Iterator<Item = Looked> + '_ {
        let paths = self.store.paths_below(FOLDER, None, Count::new(PATHS_MAX as u32)).paths;
        let in_project = paths.into_iter().map(|path| path.to_string()).filter(|path| is_map_file(path)).map(move |path| {
            let map = self.in_project(&path).and_then(|text| parsed(&text));
            (path, RegmapOrigin::Project, map)
        });
        let on_pc = self.on_pc.iter().map(move |path| {
            let map = self.at_pc(path).and_then(|text| parsed(&text));
            (path.0.to_string(), RegmapOrigin::Pc, map)
        });
        in_project.chain(on_pc)
    }

    /// The text of the file of the project at `path`.
    fn in_project(&self, path: &str) -> Result<String, String> {
        let blob = sw_data::files::find(&self.store, path).map_err(|why| why.to_string())?;
        text_of(Bytes::new(blob.len), |at| self.store.blob_at(&blob, at).map_err(|why| why.to_string()))
    }

    /// The text of the file of this PC at `path`.
    fn at_pc(&self, path: &DataPathOwned) -> Result<String, String> {
        let at = DataRefOwned { place: DataPlaceOwned::Pc, path: path.clone() };
        match self.process.elsewhere(&at).map_err(|why| why.to_string())? {
            Elsewhere::File(file) => text_of(file.size(), |at| file.read_at(at).map_err(|why| why.to_string())),
            Elsewhere::Stored { .. } => Err("it is no file".to_owned()),
        }
    }
}

/// The paths of the map files of this PC. Where they cannot be listed there are none, and the log says why.
async fn on_pc<H: LibraryHost>(process: &H, cx: &CallContext) -> Vec<DataPathOwned> {
    let mut paths = Vec::new();
    let mut after = None;
    while paths.len() < PATHS_MAX {
        let query = EntryQueryOwned {
            place: DataPlaceOwned::Pc,
            under: MaxLen::new(FOLDER.to_owned()).ok().map(DataPathOwned),
            kind: None,
            text: None,
            sort: EntrySort::Path,
        };
        let page = match process.entries_elsewhere(cx, query, after).await {
            Ok(page) => page,
            Err(error) => {
                logweaver_marks::warn!(
                    name: "library.pc_regmaps_unread",
                    "the register maps of this PC cannot be listed: {error}",
                    error: str = Text::format(format_args!("{error}")).as_str()
                );
                break;
            }
        };
        paths.extend(
            page.entries
                .into_inner()
                .into_iter()
                .map(|entry| entry.path)
                .filter(|path| is_map_file(path.0.as_str())),
        );
        after = page.next;
        if after.is_none() {
            break;
        }
    }
    paths.truncate(PATHS_MAX);
    paths
}

/// Whether the file at `path` lies in [FOLDER] itself and is named as a map. What lies in a folder below is not looked at.
fn is_map_file(path: &str) -> bool {
    let name = path.strip_prefix(FOLDER).and_then(|rest| rest.strip_prefix('/')?.strip_suffix(ENDING));
    name.is_some_and(|name| !name.is_empty() && !name.contains('/'))
}

/// The map a file with `text` holds.
fn parsed(text: &str) -> Result<ChipMap, String> {
    file::parse(text).map_err(|why| why.to_string())
}

/// The text of a map file of `size`, whose bytes from a place on `read` gives.
fn text_of(size: Bytes<u64>, read: impl Fn(Bytes<u64>) -> Result<Vec<u8>, String>) -> Result<String, String> {
    if size.get() > file::FILE_MAX as u64 {
        return Err(format!("it is longer than {} bytes", file::FILE_MAX));
    }
    let mut bytes = Vec::new();
    while (bytes.len() as u64) < size.get() {
        let part = read(Bytes::new(bytes.len() as u64))?;
        if part.is_empty() {
            return Err("it ends before its length".to_owned());
        }
        bytes.extend(part);
    }
    String::from_utf8(bytes).map_err(|why| why.to_string())
}

/// The chips that may sit at the 7-bit address `address`, those with a map in the app first.
pub(crate) fn chips_at(address: u8) -> Reply<Vec<UsualChipOwned>> {
    if !(ADDRESS_MIN..=ADDRESS_MAX).contains(&address) {
        return Err(CallError::Api(LibraryError::BadAddress));
    }
    let told = |usual: &addresses::UsualChip| Ok(UsualChipOwned { chip: text(usual.chip)?, map: usual.map.map(text).transpose()? });
    let (with_map, without): (Vec<_>, Vec<_>) = addresses::chips_at(address).partition(|usual| usual.map.is_some());
    with_map.into_iter().chain(without).map(told).collect()
}

/// At most `most` registers of `map`, from the register `from` on, or from the first.
fn page_of((map, origin): (&ChipMap, RegmapOrigin), from: Option<&str>, most: usize) -> Reply<RegmapPageOwned> {
    let mut rest = map
        .registers
        .iter()
        .skip_while(|register| from.is_some_and(|from| register.name != from))
        .peekable();
    if from.is_some() && rest.peek().is_none() {
        return Err(CallError::Api(LibraryError::UnknownRegister));
    }
    let registers: Vec<RegisterInfoOwned> =
        rest.by_ref().take(most).map(|register| register_info(map, register)).collect::<Result<_, _>>()?;
    Ok(RegmapPageOwned {
        map: info(map, origin)?,
        registers: MaxLen::new(registers).map_err(too_long)?,
        next: rest.next().map(|register| text(&register.name)).transpose()?,
    })
}

/// A map as the library lists it.
fn info(map: &ChipMap, origin: RegmapOrigin) -> Reply<RegmapInfoOwned> {
    Ok(RegmapInfoOwned {
        id: text(&map.id)?,
        chip: text(&map.chip)?,
        description: text(&map.description)?,
        origin,
        address: map.address,
        check: map.check.as_ref().map(check_info).transpose()?,
        register_address: Bytes::new(match map.register_address {
            AddressWidth::One => 1,
            AddressWidth::Two => 2,
        }),
        is_address_a_register: map.step == AddressStep::Register,
    })
}

/// How a chip is told, as the library lists it.
fn check_info(check: &sw_regmap::ChipCheck) -> Reply<ChipCheckOwned> {
    let bytes = |bytes: Vec<u8>| MaxLen::new(bytes).map_err(too_long);
    Ok(ChipCheckOwned {
        ask: bytes(check.ask.clone())?,
        from: bytes(check.from.clone())?,
        expect: bytes(check.expect.iter().map(|byte| byte.value).collect())?,
        mask: bytes(check.expect.iter().map(|byte| byte.mask).collect())?,
    })
}

/// A register as the library lists it.
fn register_info(map: &ChipMap, register: &ChipRegister) -> Reply<RegisterInfoOwned> {
    Ok(RegisterInfoOwned {
        name: text(&register.name)?,
        address: u64::from(register.address),
        group: map
            .groups
            .iter()
            .find(|group| group.holds(register))
            .map_or_else(|| Ok(MaxLen::default()), |group| text(&group.name))?,
        description: text(&register.description)?,
        width: u8::try_from(register.width.bytes())
            .ok()
            .and_then(|bytes| Bytes::try_new(bytes).ok())
            .expect("a register is one to four bytes"),
        order: match register.order {
            ByteOrder::LowFirst => RegisterOrder::LowFirst,
            ByteOrder::HighFirst => RegisterOrder::HighFirst,
        },
        access: match register.access {
            Access::Read => RegisterAccess::Read,
            Access::ReadWrite => RegisterAccess::ReadWrite,
            Access::ClearBits => RegisterAccess::ClearBits,
        },
        value: value_info(&register.value)?,
    })
}

/// What a register holds, as the library lists it.
fn value_info(value: &ChipValue) -> Reply<RegisterValueOwned> {
    Ok(match value {
        ChipValue::Number(scale) => RegisterValueOwned::Number {
            signed: scale.signed,
            times: scale.times,
            divide: scale.divide,
            plus: scale.plus,
            decimals: scale.decimals,
            unit: text(&scale.unit)?,
        },
        ChipValue::Bits(fields) => {
            let fields: Vec<_> = fields.iter().map(field_info).collect::<Result<_, _>>()?;
            RegisterValueOwned::Bits { fields: MaxLen::new(fields).map_err(too_long)? }
        }
    })
}

/// A field as the library lists it.
fn field_info(field: &ChipField) -> Reply<RegisterFieldOwned> {
    let values: Vec<_> = field.values.iter().map(|value| text(value)).collect::<Result<_, _>>()?;
    Ok(RegisterFieldOwned {
        name: text(&field.name)?,
        high: field.high,
        low: field.low,
        description: text(&field.description)?,
        values: MaxLen::new(values).map_err(too_long)?,
    })
}

/// A text of the map, which its limit in the library always holds.
fn text<const MAX: usize>(text: &str) -> Reply<MaxLen<String, MAX>> {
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

    /// A page of a map of the app.
    fn page(id: &str, from: Option<&str>) -> Reply<RegmapPageOwned> {
        let (map, origin) = in_app(id).expect("a map of the app");
        page_of((&map, origin), from, REGISTERS_PAGE_MAX)
    }

    /// The map of the app in a file `name` of `origin`, under the id `id`.
    fn looked(name: &str, origin: RegmapOrigin, id: &'static str) -> Looked {
        let map = ChipMap { id: id.into(), ..ChipMap::from(&BQ769X2) };
        (format!("{FOLDER}/{name}{ENDING}"), origin, Ok(map))
    }

    fn origins(files: Vec<Looked>) -> Vec<(String, RegmapOrigin)> {
        let maps = listed(files.into_iter()).expect("the maps fit");
        maps.into_iter().map(|map| (map.id.to_string(), map.origin)).collect()
    }

    #[test]
    fn the_maps_are_listed_by_their_ids() {
        let files = vec![looked("z", RegmapOrigin::Project, "zz"), looked("a", RegmapOrigin::Pc, "aa")];
        let all = [
            ("aa", RegmapOrigin::Pc),
            ("bq769x2", RegmapOrigin::App),
            ("zz", RegmapOrigin::Project),
        ];
        assert_eq!(origins(files), all.map(|(id, origin)| (id.to_owned(), origin)));
    }

    #[test]
    fn of_one_id_the_project_goes_before_this_pc_and_this_pc_before_the_app() {
        let pc = || looked("mine", RegmapOrigin::Pc, "bq769x2");
        assert_eq!(origins(vec![pc()]), [("bq769x2".to_owned(), RegmapOrigin::Pc)]);
        let both = vec![looked("ours", RegmapOrigin::Project, "bq769x2"), pc()];
        assert_eq!(origins(both), [("bq769x2".to_owned(), RegmapOrigin::Project)]);
    }

    #[test]
    fn a_file_that_is_no_map_is_not_listed() {
        let bad = (format!("{FOLDER}/bad.toml"), RegmapOrigin::Project, Err("line 3: no address".to_owned()));
        assert_eq!(origins(vec![bad]), [("bq769x2".to_owned(), RegmapOrigin::App)]);
    }

    #[test]
    fn only_a_toml_file_of_the_folder_itself_is_a_map_file() {
        assert!(is_map_file("files/regmaps/ina226.toml"));
        for other in [
            "files/regmaps/old/ina226.toml",
            "files/regmaps/.toml",
            "files/regmaps/notes.md",
            "files/regmaps2/a.toml",
        ] {
            assert!(!is_map_file(other), "{other}");
        }
    }

    #[test]
    fn a_file_is_read_in_parts_up_to_its_limit() {
        let whole = "id = \"ina226\"";
        let part = |at: Bytes<u64>| Ok(whole.bytes().skip(at.get() as usize).take(4).collect());
        assert_eq!(text_of(Bytes::new(whole.len() as u64), part).as_deref(), Ok(whole));
        assert!(text_of(Bytes::new(99), part).is_err(), "it ends too soon");
        assert!(text_of(Bytes::new(file::FILE_MAX as u64 + 1), part).is_err(), "it is too long");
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
        let map = ChipMap::from(&BQ769X2);
        let mut names = Vec::new();
        let mut from = None;
        loop {
            let page = page_of((&map, RegmapOrigin::App), from.as_deref(), 10).expect("a page");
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
    fn a_register_says_how_its_bytes_make_a_value() {
        let page = page("bq769x2", Some("Cell 1 Voltage")).expect("a map");
        assert_eq!((page.map.origin, page.map.address, page.map.check.is_some()), (RegmapOrigin::App, Some(0x08), true));
        let cell = &page.registers[0];
        assert_eq!(cell.group.as_str(), "Cells");
        assert_eq!((cell.width.get(), cell.order, cell.access), (2, RegisterOrder::LowFirst, RegisterAccess::Read));
        let RegisterValueOwned::Number { signed: true, decimals: 3, divide: 1, unit, .. } = &cell.value else {
            panic!("{:?}", cell.value);
        };
        assert_eq!(unit.as_str(), "V");
    }

    #[test]
    fn a_chip_is_guessed_by_its_address() {
        let chips = chips_at(0x08).expect("an address");
        assert_eq!(chips[0].map.as_ref().map(|map| map.as_str()), Some("bq769x2"), "one with a map comes first");
        for reserved in [0x07, 0x78, 0xff] {
            assert!(matches!(chips_at(reserved), Err(CallError::Api(LibraryError::BadAddress))));
        }
    }

    #[test]
    fn what_no_map_has_is_an_error() {
        assert!(in_app("ina228").is_none());
        assert!(matches!(page("bq769x2", Some("Coffee")), Err(CallError::Api(LibraryError::UnknownRegister))));
    }
}

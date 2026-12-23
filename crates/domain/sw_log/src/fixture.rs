//! A firmware file made in memory, for tests.

use object::write::{Object, Result, Symbol, SymbolSection};
use object::{Architecture, BinaryFormat, Endianness, SectionKind, SymbolFlags, SymbolKind, SymbolScope};

/// The type of a note that holds a build id.
const NT_GNU_BUILD_ID: u32 = 3;

/// An ELF file with the build id `build_id` (none when empty), whose log is encoded as `encoding`: `raw` or `rzcobs`.
///
/// Each of `entries` is a tag of defmt and its text: `("defmt_info", "sample {=u32}")`. The first has index 1.
///
/// # Errors
///
/// When the file cannot be written.
pub fn elf(build_id: &[u8], encoding: &str, entries: &[(&str, &str)]) -> Result<Vec<u8>> {
    let mut elf = Object::new(BinaryFormat::Elf, Architecture::Arm, Endianness::Little);
    if !build_id.is_empty() {
        let note = elf.add_section(Vec::new(), b".note.gnu.build-id".to_vec(), SectionKind::Note);
        elf.append_section_data(note, &build_id_note(build_id), 4);
    }
    let defmt = elf.add_section(Vec::new(), b".defmt".to_vec(), SectionKind::Other);
    elf.append_section_data(defmt, &vec![0; entries.len() + 1], 1);
    symbol(&mut elf, "_defmt_version_ = 4", (0, SymbolSection::Absolute));
    symbol(&mut elf, &format!("_defmt_encoding_ = {encoding}"), (0, SymbolSection::Absolute));
    for (index, (tag, data)) in (1_u64..).zip(entries) {
        let name = serde_json::json!({
            "package": "fixture", "disambiguator": index.to_string(), "tag": tag, "data": data, "crate_name": "fixture",
        });
        symbol(&mut elf, &name.to_string(), (index, SymbolSection::Section(defmt)));
    }
    elf.write()
}

/// Adds the symbol `name` with its value and the section it lies in.
fn symbol(elf: &mut Object<'_>, name: &str, (value, section): (u64, SymbolSection)) {
    elf.add_symbol(Symbol {
        name: name.as_bytes().to_vec(),
        value,
        size: 1,
        kind: SymbolKind::Data,
        scope: SymbolScope::Dynamic,
        weak: false,
        section,
        flags: SymbolFlags::None,
    });
}

/// The note that holds `build_id`.
fn build_id_note(build_id: &[u8]) -> Vec<u8> {
    let name = b"GNU\0";
    let mut note = Vec::new();
    for word in [name.len() as u32, build_id.len() as u32, NT_GNU_BUILD_ID] {
        note.extend_from_slice(&word.to_le_bytes());
    }
    note.extend_from_slice(name);
    note.extend_from_slice(build_id);
    note
}

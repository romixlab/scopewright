---
id: LOG-1
title: Device log
status: wip
summary: The lines a device logs, decoded with the table of its firmware file, live and on the timeline.
code:
  - crates/domain/sw_log/src/log.rs
  - crates/domain/sw_log/src/firmware.rs
  - crates/domain/sw_log/src/build_id.rs
  - crates/domain/sw_log/src/search.rs
  - crates/domain/sw_log/src/opened.rs
  - crates/domain/sw_log/src/released.rs
  - crates/domain/sw_log/src/off_thread.rs
  - crates/domain/sw_log/src/table.rs
  - crates/domain/sw_log/src/layout.rs
  - crates/domain/sw_log/src/decode.rs
  - crates/domain/sw_log/src/show.rs
  - crates/domain/sw_log/src/lines.rs
  - crates/domain/sw_portwright_update/src/files.rs
  - crates/foundation/sw_settings/src/log.rs
  - crates/product/scopewright/src/app/firmware.rs
  - crates/ui/sw_log_ui/src/panel.rs
  - crates/ui/sw_log_ui/src/file.rs
  - crates/ui/sw_log_ui/src/shelf.rs
  - crates/ui/sw_log_ui/src/sources.rs
  - crates/ui/sw_log_ui/src/lines.rs
  - crates/ui/sw_log_ui/src/pick.rs
tests:
  - crates/domain/sw_log/tests/it/main.rs
  - crates/domain/sw_log/tests/it/search.rs
  - crates/domain/sw_portwright_update/tests/it/files.rs
  - crates/ui/sw_log_ui/tests/it/log.rs
  - crates/ui/sw_log_ui/tests/it/found.rs
agents:
  area: devices
  can: Read the defmt log of a device in a panel, with the ELF file of its firmware found by the build id.
  reach: [layouts.open_widget#device-log, window]
  lacks: No command reads the decoded lines, and they are not on the timeline. Only the person fetches a released file.
  words: [firmware log, trace, ELF, build id]
---

The Log panel follows the device's log and reads it with the ELF file of its firmware. A file of another build or
encoding is refused. Until a file is open, the lines are bytes and the panel says why once. A frame the file cannot
read is shown as its bytes with the reason, and a gap says how many frames are missing. The panel keeps the last 1 000
entries and filters by level.

The file is found by the build id the device tells. The panel says which file is open and where it was found.

1. On this PC, once for each device that comes: the files and folders in `WW_ELF_PATH`, the folders under `[elf] dirs`
   in `ww/config.toml`, then the cache `ww/elf/BUILD_ID.elf`, each in the system's own place. A folder's own files are
   looked at, not those of folders in it.
2. In the vendor's release, for a Portwright that runs a released firmware. "Get it from the release" says from where
   and how large at most, and nothing is fetched before the click. The address is made of the repository, the version's
   numbers and the variant. The sum, the signature, the version, the variant and the build id decide about the file.
3. Picked by the person with "Open file", also in a browser page, which has this step alone.

A fetched or picked file of the device's build is kept in the cache. `log.fetch_firmware_files`, off by default, fetches
the released file without a click, once for each build. No project and no checkout can turn it on.

A file is read off the thread that draws. At most 64 places and 2 000 entries of a folder are looked at, and a file may
have 256 MiB; the panel says where the search stopped. The build id becomes a file name only as its hex digits.

The frames are decoded here, not with defmt-decoder; defmt-parser reads the format strings. Each length is checked
against the bytes left. Nesting, the number of values and the length of a line have a limit. The fuzz target is
`defmt_frame`. A display hint the app does not know, `:cbor` among them, changes nothing.

Left: the lines on the timeline, released files of other devices than a Portwright, and logs sent as text.

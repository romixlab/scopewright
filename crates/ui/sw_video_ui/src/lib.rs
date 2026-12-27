//! The person's side of a film (PLAT-82): the tool, the outline, the chip and the note of a clip that is ready.

// The edges of the crate map; each `as _` goes once code names the crate.
use egui as _;
use sw_across as _;
use sw_api as _;
use sw_commands as _;
use sw_panels as _;
use sw_record_ui as _;
use sw_video as _;
use ve_basics as _;
use ve_picture as _;
use ve_theme as _;

#[cfg(test)]
mod tests {
    use egui_kittest as _;
    use sw_ui_testkit as _;
}

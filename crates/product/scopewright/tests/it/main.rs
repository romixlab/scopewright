//! The crate's integration tests as one binary: each module is one area.

#[cfg(unix)]
mod agent_ends;
#[cfg(unix)]
mod agent_panel;
mod agent_tiles;
mod agents;
#[cfg(unix)]
mod agents_socket;
mod always;
mod analysis;
#[cfg(target_os = "linux")]
mod apart;
mod asked;
mod at_playhead;
mod audio_input;
#[cfg(windows)]
mod audio_panel;
mod call_cli;
mod camera;
mod camera_preview;
mod chart_cli;
mod charts;
mod check_cli;
mod closed_tiles;
mod config_project;
mod data_import;
mod data_outside;
mod dated;
mod dbc;
mod demo_arm;
mod demo_loop;
mod demo_tiles;
mod demo_tour;
mod desks;
mod devices;
mod drawing;
mod example_data;
mod export_cli;
mod export_modules;
mod first_device;
mod guide;
mod guide_cli;
mod headless;
mod import;
mod import_menu;
mod inspector;
#[cfg(target_os = "linux")]
mod install;
mod keep;
#[cfg(unix)]
mod lasso;
mod last_run;
mod layout_text;
mod layouts;
mod link_chip;
mod log;
mod module_menu;
mod notices;
mod onto;
mod open;
mod open_link;
mod opens_on_span;
mod opens_still;
mod page_saves;
mod pages;
mod picture;
mod pictures_alone;
mod project_layout;
mod project_settings;
mod projects;
mod quit_ask;
mod quit_scripts;
mod quitting;
mod readme;
mod record_panel;
pub(crate) mod recover;
mod replaced;
mod report;
mod report_send;
mod reveal;
mod robot;
mod robot_pictures;
mod saved;
mod script_arm;
mod script_cli;
mod script_menu;
mod script_on_item;
mod script_on_time;
mod script_safe;
mod script_tour;
mod script_track;
mod scripts_run;
mod self_skill;
mod settings;
mod settled;
mod sharing;
mod skill_cli;
#[cfg(windows)]
mod sound_card;
#[cfg(unix)]
mod start_page;
mod stop;
mod storage;
mod tabs;
mod terminals;
mod tiles;
mod timeline_bar;
mod transport;
mod ui;
mod undo;
mod updates;
mod video_floats;
mod video_live;
mod video_private;
mod video_render;
mod video_voice;
mod ways_in;
mod windows;

/// The package's program, which the examples lie beside.
pub(crate) const PROGRAM: &str = env!("CARGO_BIN_EXE_scopewright");

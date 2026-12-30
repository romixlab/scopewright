//! Pictures of the Agent panel in each of its states and widths, dark and light (AI-38).

use super::looked::Look as Found;
use super::panel::Now;
use super::shared::Pc;
use super::{Last, StartPage};
use egui::{Theme, vec2};
use egui_kittest::{Harness, SnapshotResults};
use sw_agent::{FarPrograms, KeptHere, NotFound, Preset, Remote, TileId};
use sw_ui_testkit::snapshot_options;

/// A picture of the panel.
struct Look {
    page: StartPage,
    last: Option<Last>,
    starts: Vec<Preset>,
    is_open: bool,
}

/// A PC with every program, in the folder of a project.
fn day() -> Look {
    let programs = Preset::ALL.into_iter().filter_map(|preset| Some((preset, Ok(preset.program()?.into()))));
    let mut page = StartPage {
        is_known: true,
        folder: "/work/portwright/firmware/bring-up".to_owned(),
        ..StartPage::default()
    };
    page.known.programs = programs.collect();
    let kept = KeptHere {
        preset: Some(Preset::Claude),
        folder: Some("/work/portwright/firmware/bring-up".into()),
        ..KeptHere::default()
    };
    Look {
        page,
        last: Some(Last { tile: TileId(7), kept }),
        starts: Vec::new(),
        is_open: false,
    }
}

fn missing() -> Look {
    let mut look = day();
    let not_found = NotFound { program: "codex".to_owned(), searched: Vec::new() };
    for (preset, found) in &mut look.page.known.programs {
        if *preset == Preset::Codex {
            *found = Err(not_found.clone());
        }
    }
    look
}

fn there() -> Look {
    let mut look = day();
    let remote = Remote {
        name: String::new(),
        host: "ann@lab-pc.example.org".to_owned(),
        preset: Preset::Codex,
        command: "codex".to_owned(),
        folder: "~/bring-up".to_owned(),
    };
    look.page.picks.pc = Some(Pc { host: remote.host.clone(), folder: remote.folder.clone() });
    look.page.there = Some(Found::Has(FarPrograms::new(vec![Preset::Claude, Preset::Codex, Preset::Gemini])));
    look.page.known.hosts = ["build-1", "build-2", "scope-pi", "desk"].map(str::to_owned).into();
    look.page.known.remotes = vec![remote.clone()];
    look.last = Some(Last {
        tile: TileId(7),
        kept: KeptHere {
            preset: Some(Preset::Codex),
            remote: Some(remote),
            ..KeptHere::default()
        },
    });
    look
}

/// The other PC lacks a program.
fn missing_there() -> Look {
    let mut look = there();
    look.page.there = Some(Found::Has(FarPrograms::new(vec![Preset::Claude, Preset::Codex])));
    look
}

/// The app got into the other PC only with a question.
fn asks() -> Look {
    let mut look = there();
    look.page.there = Some(Found::Asks);
    look
}

/// Takes the picture `name` of `look`, `width` points wide in `theme`, into the `taken` ones.
fn picture(taken: &mut SnapshotResults, name: &str, (width, theme): (f32, Theme), look: Look) {
    let mut h = Harness::builder()
        .with_context_setup(ve_theme::setup)
        .with_size(vec2(width, 600.0))
        .wgpu()
        .build_ui_state(
            |ui, look: &mut Look| {
                let now = Now { last: look.last.as_ref(), starts: &look.starts };
                let _asked = look.page.panel(ui, &now, &mut look.is_open);
            },
            look,
        );
    h.ctx.set_theme(theme);
    h.run_steps(8);
    h.snapshot_options(name, &snapshot_options());
    taken.extend(h.take_snapshot_results());
}

#[test]
fn the_panel_fits_its_widths() {
    let mut taken = SnapshotResults::new();
    for theme in [Theme::Dark, Theme::Light] {
        for width in [190.0, 250.0, 400.0] {
            picture(&mut taken, &format!("panel_{width}_{theme:?}").to_lowercase(), (width, theme), day());
        }
    }
}

#[test]
fn every_state_has_its_words() {
    let looks: [(&str, fn() -> Look); 7] = [
        ("missing", missing),
        ("starting", || Look { starts: vec![Preset::Claude], ..day() }),
        ("there", there),
        ("there_missing", missing_there),
        ("there_asks", asks),
        ("open", || Look { is_open: true, ..there() }),
        ("first", || Look { last: None, ..day() }),
    ];
    let mut taken = SnapshotResults::new();
    for theme in [Theme::Dark, Theme::Light] {
        for (name, look) in looks {
            picture(&mut taken, &format!("panel_{name}_{theme:?}").to_lowercase(), (250.0, theme), look());
        }
        picture(&mut taken, &format!("panel_missing_narrow_{theme:?}").to_lowercase(), (190.0, theme), missing());
    }
}

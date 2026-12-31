//! The robots and meshes dropped on a window or picked in its dialogs (FILE-32): a window of their own shows what is in each
//! before the project takes it in.

use crate::window::Window;
use eframe::egui;
use std::path::{Path, PathBuf};
use sw_poses_ui::{ROBOT_ENDINGS, is_model};

/// Those of `dropped` that are imported by themselves: a mesh that lies beside or below a robot file of the same drop comes with
/// that robot.
fn apart(dropped: Vec<PathBuf>) -> Vec<PathBuf> {
    let is_robot = |file: &Path| {
        let ending = file.extension();
        ending.is_some_and(|ending| ROBOT_ENDINGS.iter().any(|robot| ending.eq_ignore_ascii_case(robot)))
    };
    let folders: Vec<PathBuf> = dropped
        .iter()
        .filter(|file| is_robot(file))
        .filter_map(|file| file.parent())
        .map(Path::to_path_buf)
        .collect();
    let comes_along = |file: &Path| !is_robot(file) && folders.iter().any(|folder| file.starts_with(folder));
    dropped.into_iter().filter(|file| !comes_along(file)).collect()
}

impl Window {
    /// Takes the robots and meshes out of what was dropped on the window; the rest stays for [Self::take_drops].
    pub(crate) fn take_model_drops(&mut self, ctx: &egui::Context) {
        if !ctx.input(|input| input.raw.dropped_files.iter().any(|file| is_model(file.path()))) {
            return;
        }
        let dropped = ctx.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
        let (models, others): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|file| is_model(file.path()));
        ctx.input_mut(|input| input.raw.dropped_files = others);
        for file in apart(models.iter().map(|file| file.path().to_path_buf()).collect()) {
            self.open_model(ctx, file);
        }
    }

    /// Follows the robots and meshes picked in a dialog, and draws the window that shows one.
    pub(crate) fn follow_models(&mut self, ctx: &egui::Context) {
        for file in self.files.take_models() {
            self.open_model(ctx, file);
        }
        self.models.ui(ctx);
    }

    fn open_model(&mut self, ctx: &egui::Context, file: PathBuf) {
        let name = sw_panels::shown_name(&file.file_name().unwrap_or(file.as_os_str()).to_string_lossy());
        match self.commands.picked_file(file) {
            Some(picked) => self.models.open(ctx, picked),
            None => self.warn(format!("{name} was not imported: the page holds it no more, so pick it again")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mesh_dropped_with_its_robot_comes_with_it() {
        let paths = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
        let dropped = paths(&["/arm/crane.urdf", "/arm/meshes/hook.stl", "/other/bracket.stl"]);
        assert_eq!(apart(dropped), paths(&["/arm/crane.urdf", "/other/bracket.stl"]));
        assert_eq!(apart(paths(&["/arm/hook.stl"])), paths(&["/arm/hook.stl"]), "alone it is imported alone");
    }
}

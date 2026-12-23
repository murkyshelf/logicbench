//! Native desktop editor and toolkit-independent circuit interaction.

pub mod assets;
pub mod canvas;
pub mod controller;
mod desktop;
mod workflows;
mod spice_job;
mod synthesis;
pub use spice_job::run_spice_worker;
pub mod render;

pub use canvas::{ActiveTool, CanvasCursor, CanvasKey, CanvasState, MouseBtn};
pub use controller::IdeController;
use logisim_data::prefs::AppPreferences;
use std::path::PathBuf;

/// Launches the native desktop editor.
pub fn launch_gui(initial_files: Vec<PathBuf>, prefs: AppPreferences) -> anyhow::Result<()> {
    desktop::launch(initial_files, prefs)
}

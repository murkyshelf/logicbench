//! `.circ` XML project serialization, `.lsebdl` project bundles, library imports,
//! legacy format upgrades, and atomic `.bak` save/recovery helpers.

pub mod bundle;
pub mod loader;
pub mod version;
pub mod xml_reader;
pub mod xml_writer;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum FileError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("XML parse error: {0}")]
    XmlParse(#[from] roxmltree::Error),
    #[error("ZIP bundle error: {0}")]
    Zip(#[from] zip::result::ZipError),
    #[error("SPICE/ASC error: {0}")]
    Spice(#[from] logisim_spice::SpiceError),
    #[error("project file format error: {0}")]
    Format(String),
}

pub use bundle::{load_lsebdl, save_lsebdl, BundleManifest, LoadedBundle};
pub use loader::{
    autosave_path_for, determine_backup_path, open_project, save_project,
};
pub use version::LogisimVersion;
pub use xml_reader::{
    builtin_desc_to_library_id, ensure_vhdl_compatibility, library_id_to_builtin_desc,
    read_circ_file, read_circ_str,
};
pub use xml_writer::{write_circ_file, write_circ_str};

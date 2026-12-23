use crate::bundle::{load_lsebdl, save_lsebdl, BUNDLE_EXTENSION};
use crate::xml_reader::read_circ_file;
use crate::xml_writer::write_circ_file;
use crate::FileError;
use logisim_core::project::ProjectFile;
use logisim_core::FactoryRegistry;
use std::path::{Path, PathBuf};
pub(crate) fn parent_dir(path: &Path) -> &Path {
    match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    }
}

/// Computes the `.bak` / `.bak2`..`.bak20` backup filename matching `Loader.determineBackupName`.
pub fn determine_backup_path(base: &Path) -> Option<PathBuf> {
    let dir = parent_dir(base);
    let fname = base.file_name()?.to_str()?;
    let stem = fname.strip_suffix(".circ").unwrap_or(fname);
    for i in 1..=20 {
        let ext = if i == 1 {
            ".bak".to_string()
        } else {
            format!(".bak{i}")
        };
        let candidate = dir.join(format!("{stem}{ext}"));
        if !candidate.exists() {
            return Some(candidate);
        }
    }
    None
}

/// Computes the autosave path `.<filename>.autosave` matching `Loader.determineAutosaveName`.
pub fn autosave_path_for(base: &Path) -> PathBuf {
    let dir = parent_dir(base);
    let fname = base
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("unnamed.circ");
    let ext = if fname.ends_with(".circ") {
        ".autosave"
    } else {
        ".circ.autosave"
    };
    dir.join(format!(".{fname}{ext}"))
}

/// Opens a `.circ` XML project file, `.lsebdl` project bundle, or LTspice `.asc` schematic.
pub fn open_project(
    path: impl AsRef<Path>,
    registry: &FactoryRegistry,
) -> Result<ProjectFile, FileError> {
    let p = path.as_ref();
    let lower = p
        .to_str()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    let mut pf = if lower.ends_with(BUNDLE_EXTENSION) {
        load_lsebdl(p, registry)?.project
    } else if lower.ends_with(".asc") {
        logisim_spice::import_asc_file(p, registry)?
    } else {
        read_circ_file(p, registry)?
    };
    pf.file_path = Some(p.to_path_buf());
    Ok(pf)
}

/// Atomically saves a project to `.circ` (using numbered backups like `Loader.save`), `.lsebdl`, or `.asc`.
pub fn save_project(file: &mut ProjectFile, dest: impl AsRef<Path>) -> Result<(), FileError> {
    let dest = dest.as_ref();
    let lower = dest
        .to_str()
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();
    if lower.ends_with(".asc") {
        let circ = file
            .circuits
            .get(&file.main_circuit)
            .ok_or_else(|| FileError::Format(format!("Main circuit '{}' not found", file.main_circuit)))?;
        let asc = logisim_spice::export_circuit_to_asc(circ);
        crate::xml_writer::atomic_write_bytes(dest, asc.as_bytes())?;
        file.file_path = Some(dest.to_path_buf());
        return Ok(());
    }
    if lower.ends_with(BUNDLE_EXTENSION) {
        let main_name = file
            .file_path
            .as_deref()
            .and_then(|p| p.file_name())
            .and_then(|s| s.to_str())
            .filter(|s| s.ends_with(".circ"))
            .unwrap_or("project.circ")
            .to_string();
        save_lsebdl(file, dest, &main_name, None)?;
        file.file_path = Some(dest.to_path_buf());
        return Ok(());
    }

    if dest.is_file() && !dest.is_symlink() {
        // Preserve the previous version without ever moving the live path away.
        if let Some(path) = determine_backup_path(dest) {
            let mut backup = tempfile::NamedTempFile::new_in(parent_dir(dest))?;
            std::io::copy(&mut std::fs::File::open(dest)?, &mut backup)?;
            backup.as_file().sync_all()?;
            backup.persist_noclobber(path).map_err(|e| e.error)?;
        }
    }
    write_circ_file(file, dest)?;
    file.file_path = Some(dest.to_path_buf());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn determine_backup_path_rotates_up_to_20() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let base = dir.join("demo.circ");

        assert_eq!(determine_backup_path(&base), Some(dir.join("demo.bak")));
        std::fs::write(dir.join("demo.bak"), "b1").expect("write .bak");
        assert_eq!(determine_backup_path(&base), Some(dir.join("demo.bak2")));

        for i in 2..=20 {
            std::fs::write(dir.join(format!("demo.bak{i}")), "b").expect("write .bakN");
        }
        assert_eq!(determine_backup_path(&base), None);

    }

    #[test]
    fn save_project_overwrites_safely_and_keeps_previous_version() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let dest = dir.join("circuit.circ");
        let existing_bak = dir.join("circuit.bak");
        let autosave = autosave_path_for(&dest);

        std::fs::write(&dest, "old-content").expect("seed dest");
        std::fs::write(&existing_bak, "user-bak").expect("seed existing .bak");
        std::fs::write(&autosave, "stale-autosave").expect("seed autosave");

        let mut pf = ProjectFile::new("top");
        pf.options.sim_limit = 4096;
        save_project(&mut pf, &dest).expect("save_project should succeed");

        assert_eq!(pf.file_path.as_deref(), Some(dest.as_path()));
        assert_eq!(std::fs::read_to_string(autosave).unwrap(), "stale-autosave");
        assert_eq!(
            std::fs::read_to_string(&existing_bak).expect("read existing .bak"),
            "user-bak",
            "pre-existing .bak must not be clobbered"
        );
        assert_eq!(std::fs::read_to_string(dir.join("circuit.bak2")).unwrap(), "old-content");

        let registry = FactoryRegistry::new();
        let reopened = open_project(&dest, &registry).expect("reopen saved project");
        assert_eq!(reopened.main_circuit, "top");
        assert_eq!(reopened.options.sim_limit, 4096);

    }

    #[test]
    fn save_project_preserves_full_backup_set() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let dest = dir.join("full.circ");
        std::fs::write(&dest, "initial").expect("seed dest");
        std::fs::write(dir.join("full.bak"), "1").expect("seed .bak");
        for i in 2..=20 {
            std::fs::write(dir.join(format!("full.bak{i}")), "n").expect("seed .bakN");
        }

        let mut pf = ProjectFile::new("main");
        save_project(&mut pf, &dest).expect("save_project should succeed with fallback backup");

        let registry = FactoryRegistry::new();
        let reopened = open_project(&dest, &registry).expect("reopen saved project");
        assert_eq!(reopened.main_circuit, "main");

        let tmp_baks: Vec<_> = std::fs::read_dir(&dir)
            .expect("read dir")
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".full.circ.bak."))
            .collect();
        assert!(tmp_baks.is_empty(), "fallback backup must be cleaned up");

    }

    #[test]
    fn save_project_fails_cleanly_when_dest_is_directory() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path();
        let dest = dir.join("dir.circ");
        std::fs::create_dir_all(&dest).expect("create dir at dest");

        let mut pf = ProjectFile::new("main");
        let res = save_project(&mut pf, &dest);
        assert!(res.is_err(), "saving to a directory must fail");
        assert!(pf.file_path.is_none(), "file_path must remain unchanged on error");
        assert!(dest.is_dir(), "existing directory must remain untouched");

    }
}

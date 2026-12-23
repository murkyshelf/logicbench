use crate::version::LogisimVersion;
use crate::xml_reader::read_circ_str;
use crate::xml_writer::write_circ_str_with_libs;
use crate::FileError;
use logisim_core::project::ProjectFile;
use logisim_core::FactoryRegistry;
use roxmltree::Document;
use std::collections::{HashMap, HashSet};
use std::io::{Cursor, Read, Write};
use std::path::{Component, Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

pub const BUNDLE_EXTENSION: &str = ".lsebdl";
pub const MANIFEST_ENTRY: &str = "manifest.xml";
pub const README_ENTRY: &str = "README.md";
pub const LIBRARY_DIR: &str = "library";

/// Parsed metadata from `manifest.xml` inside an `.lsebdl` bundle.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BundleManifest {
    pub tool_name: String,
    pub tool_version: String,
    pub main_file: String,
}

/// Complete extracted contents of an `.lsebdl` project bundle.
#[derive(Clone, Debug)]
pub struct LoadedBundle {
    pub manifest: BundleManifest,
    pub project: ProjectFile,
    pub readme: Option<String>,
}

fn is_direct_filename(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && !name.contains('/')
        && !name.contains('\\')
}

fn normalize_zip_entry(name: &str) -> Result<String, FileError> {
    let norm = name.replace('\\', "/");
    for comp in Path::new(&norm).components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(FileError::Format(format!(
                    "Unsafe path traversal inside bundle entry: '{name}'"
                )));
            }
            _ => {}
        }
    }
    Ok(norm)
}

/// Saves a `ProjectFile` and any referenced `file#...` external `.circ` libraries into an `.lsebdl` ZIP bundle.
pub fn save_lsebdl(
    file: &ProjectFile,
    dest_path: impl AsRef<Path>,
    main_filename: &str,
    readme: Option<&str>,
) -> Result<(), FileError> {
    if !is_direct_filename(main_filename) {
        return Err(FileError::Format(format!(
            "Invalid main filename '{main_filename}' for bundle"
        )));
    }
    let dest = dest_path.as_ref();
    let f = std::fs::File::create(dest)?;
    let mut zip = ZipWriter::new(f);
    let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

    // 1. manifest.xml
    let manifest_xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <logisim type=\"bundle\" version=\"1\">\n\
           <meta>\n\
             <tool name=\"Logisim-evolution\" version=\"{}\"/>\n\
           </meta>\n\
           <project>\n\
             <files>\n\
               <file main=\"true\">{}</file>\n\
             </files>\n\
           </project>\n\
         </logisim>\n",
        LogisimVersion::CURRENT_STR,
        xml_escape(main_filename),
    );
    zip.start_file(MANIFEST_ENTRY, opts)?;
    zip.write_all(manifest_xml.as_bytes())?;

    // 2. Optional README.md
    if let Some(rm) = readme {
        zip.start_file(README_ENTRY, opts)?;
        zip.write_all(rm.as_bytes())?;
    }

    // 3. Gather and bundle external `file#<path>` `.circ` libraries inside `library/`
    let mut desc_overrides: HashMap<String, String> = HashMap::new();
    let mut written_libs: HashSet<String> = HashSet::new();
    let base_dir = file.file_path.as_deref().and_then(|p| p.parent());

    for lib in &file.libraries {
        if let Some(spec) = lib.desc.strip_prefix("file#") {
            let norm = spec.replace('\\', "/");
            let src_path = if Path::new(&norm).is_absolute() {
                PathBuf::from(&norm)
            } else if let Some(dir) = base_dir {
                dir.join(&norm)
            } else {
                PathBuf::from(&norm)
            };
            if let Some(fname) = src_path.file_name().and_then(|s| s.to_str()) {
                if src_path.exists() && is_direct_filename(fname) {
                    let entry_name = format!("{LIBRARY_DIR}/{fname}");
                    if written_libs.insert(entry_name.clone()) {
                        let bytes = std::fs::read(&src_path)?;
                        zip.start_file(&entry_name, opts)?;
                        zip.write_all(&bytes)?;
                    }
                    desc_overrides.insert(lib.desc.clone(), format!("file#./{entry_name}"));
                }
            }
        }
    }

    // 4. Write main `.circ`
    let main_xml = write_circ_str_with_libs(file, None, Some(&desc_overrides));
    zip.start_file(main_filename, opts)?;
    zip.write_all(main_xml.as_bytes())?;

    zip.finish()?;
    Ok(())
}

/// Reads and extracts an `.lsebdl` ZIP project bundle into memory (verifying against ZIP-slip traversal).
pub fn load_lsebdl(
    path: impl AsRef<Path>,
    registry: &FactoryRegistry,
) -> Result<LoadedBundle, FileError> {
    let bytes = std::fs::read(path.as_ref())?;
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;

    // Validate all entry paths up front
    for i in 0..archive.len() {
        let entry = archive.by_index(i)?;
        let _ = normalize_zip_entry(entry.name())?;
    }

    let manifest_xml = {
        let mut entry = archive
            .by_name(MANIFEST_ENTRY)
            .map_err(|_| FileError::Format("Bundle missing manifest.xml".into()))?;
        let mut s = String::new();
        entry.read_to_string(&mut s)?;
        s
    };
    let manifest = parse_manifest(&manifest_xml)?;
    if !is_direct_filename(&manifest.main_file) {
        return Err(FileError::Format(format!(
            "Invalid main file path in manifest.xml: '{}'",
            manifest.main_file
        )));
    }

    let readme = match archive.by_name(README_ENTRY) {
        Ok(mut entry) => {
            let mut s = String::new();
            entry.read_to_string(&mut s)?;
            Some(s)
        }
        Err(_) => None,
    };

    // Materialize to temporary directory so relative `file#./library/...` references resolve seamlessly
    let temp_dir = std::env::temp_dir().join(format!(
        "logisim_bundle_{}_{}",
        std::process::id(),
        chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
    ));
    std::fs::create_dir_all(&temp_dir)?;
    let lib_dir = temp_dir.join(LIBRARY_DIR);
    std::fs::create_dir_all(&lib_dir)?;

    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let norm = normalize_zip_entry(entry.name())?;
        if norm == manifest.main_file {
            let mut data = Vec::new();
            entry.read_to_end(&mut data)?;
            std::fs::write(temp_dir.join(&manifest.main_file), data)?;
        } else if let Some(lib_name) = norm.strip_prefix("library/") {
            if is_direct_filename(lib_name) {
                let mut data = Vec::new();
                entry.read_to_end(&mut data)?;
                std::fs::write(lib_dir.join(lib_name), data)?;
            }
        }
    }

    let main_path = temp_dir.join(&manifest.main_file);
    let main_xml = std::fs::read_to_string(&main_path).map_err(|_| {
        FileError::Format(format!(
            "Main circuit '{}' listed in manifest.xml was missing from bundle",
            manifest.main_file
        ))
    })?;
    let res = read_circ_str(&main_xml, Some(&temp_dir), registry);
    let _ = std::fs::remove_dir_all(&temp_dir);
    let project = res?;
    Ok(LoadedBundle {
        manifest,
        project,
        readme,
    })
}

fn parse_manifest(xml: &str) -> Result<BundleManifest, FileError> {
    let doc = Document::parse(xml)?;
    let root = doc.root_element();
    if root.tag_name().name() != "logisim"
        || root.attribute("type") != Some("bundle")
        || root.attribute("version") != Some("1")
    {
        return Err(FileError::Format("Invalid bundle manifest root".into()));
    }
    let mut tool_name = String::new();
    let mut tool_version = String::new();
    let mut main_file = String::new();

    for ch in root.children().filter(|n| n.is_element()) {
        match ch.tag_name().name() {
            "meta" => {
                for tc in ch.children().filter(|n| n.is_element() && n.tag_name().name() == "tool") {
                    tool_name = tc.attribute("name").unwrap_or("").to_string();
                    tool_version = tc.attribute("version").unwrap_or("").to_string();
                }
            }
            "project" => {
                for fc in ch.children().filter(|n| n.is_element() && n.tag_name().name() == "files") {
                    for f in fc.children().filter(|n| n.is_element() && n.tag_name().name() == "file") {
                        if f.attribute("main") == Some("true") {
                            main_file = f.text().unwrap_or("").trim().to_string();
                        }
                    }
                }
            }
            _ => {}
        }
    }
    if main_file.is_empty() {
        return Err(FileError::Format("Bundle manifest missing main <file>".into()));
    }
    Ok(BundleManifest {
        tool_name,
        tool_version,
        main_file,
    })
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

//! The .3mf edit itself. Knows nothing about the window.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use regex::{Captures, Regex};
use serde_json::{Map, Value};
use zip::write::SimpleFileOptions;
use zip::{ZipArchive, ZipWriter};

const CONFIG: &str = "Metadata/project_settings.config";
const OBJECT_CONFIG: &str = "Metadata/model_settings.config";
const KEY: &str = "mmu_segmented_region_max_width";
const SUFFIX: &str = "_colorshell";

#[derive(Debug)]
pub struct Converted {
    pub output: PathBuf,
    /// The previous value, or None if the project didn't have the setting.
    pub old: Option<String>,
    /// An object in the project has its own value, which may win over ours.
    pub object_override: bool,
}

/// Write a copy of `src` with the new color depth (mm) next to the original.
/// The original is only ever read.
pub fn convert(src: &Path, width: f64) -> Result<Converted, String> {
    let name = file_name(src).to_lowercase();
    if name.ends_with(".gcode.3mf") {
        return Err("This file is already sliced. Use the project .3mf instead.".into());
    }
    if !name.ends_with(".3mf") {
        return Err("Not a .3mf file.".into());
    }

    let file = File::open(src).map_err(|e| format!("Could not open the file: {e}"))?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("Not a readable .3mf file: {e}"))?;

    let config = read_entry(&mut zip, CONFIG)?.ok_or(
        "No project settings inside. Open it in Bambu Studio, save it as a project, then try again.",
    )?;
    let object_override = read_entry(&mut zip, OBJECT_CONFIG)?.is_some_and(|t| t.contains(KEY));
    let (new_config, old) = set_width(&config, &width.to_string())?;

    // Build a temp file in the same folder, then move it into place, so a
    // failure can never leave a half-written .3mf behind.
    let folder = match src.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let mut tmp = tempfile::NamedTempFile::new_in(folder)
        .map_err(|e| format!("Could not write to this folder: {e}"))?;
    write_copy(&mut zip, tmp.as_file_mut(), &new_config)
        .map_err(|e| format!("Could not write the new file: {e}"))?;

    // Temp files are private to the user by default; match the original instead.
    #[cfg(unix)]
    if let Ok(meta) = fs::metadata(src) {
        let _ = fs::set_permissions(tmp.path(), meta.permissions());
    }

    let output = save_without_overwriting(tmp, folder, src)?;
    Ok(Converted { output, old, object_override })
}

/// Turn dropped files and folders into a list of files to convert.
pub fn expand(paths: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for path in paths {
        if !path.is_dir() {
            files.push(path.clone());
            continue;
        }
        let mut found: Vec<PathBuf> = fs::read_dir(path)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|p| {
                let name = file_name(p).to_lowercase();
                p.is_file()
                    && name.ends_with(".3mf")
                    && !name.ends_with(".gcode.3mf")
                    && !name.contains(SUFFIX)
            })
            .collect();
        found.sort();
        files.extend(found);
    }
    files
}

pub fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

/// Change only our setting in the config text, leaving every other byte alone.
fn set_width(text: &str, width: &str) -> Result<(String, Option<String>), String> {
    let text = text.trim_start_matches('\u{feff}');
    let before: Map<String, Value> =
        serde_json::from_str(text).map_err(|e| format!("Unexpected settings format: {e}"))?;
    let old = before.get(KEY).map(|v| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    });

    let new_text = if old.is_some() {
        let pattern = format!(r#"("{KEY}"\s*:\s*)(?:"[^"]*"|[-\d.eE+]+)"#);
        Regex::new(&pattern)
            .expect("valid pattern")
            .replace(text, |c: &Captures| format!("{}\"{width}\"", &c[1]))
            .into_owned()
    } else {
        let comma = if before.is_empty() { "" } else { "," };
        text.replacen('{', &format!("{{\n    \"{KEY}\": \"{width}\"{comma}"), 1)
    };

    // Safety check: still valid, and different in this one setting only.
    let mut expected = before;
    expected.insert(KEY.into(), Value::String(width.into()));
    match serde_json::from_str::<Map<String, Value>>(&new_text) {
        Ok(after) if after == expected => Ok((new_text, old)),
        _ => Err(format!("Could not safely edit {KEY}.")),
    }
}

fn read_entry(zip: &mut ZipArchive<File>, name: &str) -> Result<Option<String>, String> {
    let Some(index) = zip.index_for_name(name) else {
        return Ok(None);
    };
    let mut text = String::new();
    zip.by_index(index)
        .map_err(|e| e.to_string())?
        .read_to_string(&mut text)
        .map_err(|e| format!("Could not read {name}: {e}"))?;
    Ok(Some(text))
}

fn write_copy(zip: &mut ZipArchive<File>, out: &mut File, config: &str) -> zip::result::ZipResult<()> {
    let mut writer = ZipWriter::new(out);
    for i in 0..zip.len() {
        let entry = zip.by_index_raw(i)?;
        if entry.name()? == CONFIG {
            writer.start_file(CONFIG, SimpleFileOptions::default())?;
            writer.write_all(config.as_bytes())?;
        } else {
            // Copies the compressed bytes as they are: fast, and no changes.
            writer.raw_copy_file(entry)?;
        }
    }
    writer.finish()?;
    Ok(())
}

/// fox.3mf -> fox_colorshell.3mf, then fox_colorshell_2.3mf, and so on.
fn save_without_overwriting(
    mut tmp: tempfile::NamedTempFile,
    folder: &Path,
    src: &Path,
) -> Result<PathBuf, String> {
    let stem = src.file_stem().unwrap_or_default().to_string_lossy();
    let base = stem.split(SUFFIX).next().unwrap_or(&stem);
    for n in 1..1000 {
        let number = if n == 1 { String::new() } else { format!("_{n}") };
        let output = folder.join(format!("{base}{SUFFIX}{number}.3mf"));
        match tmp.persist_noclobber(&output) {
            Ok(_) => return Ok(output),
            Err(e) if e.error.kind() == std::io::ErrorKind::AlreadyExists => tmp = e.file,
            Err(e) => return Err(format!("Could not save the new file: {}", e.error)),
        }
    }
    Err("Too many copies of this file already exist.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(path: &Path, config: Option<&str>, objects: Option<&str>) {
        let mut z = ZipWriter::new(File::create(path).unwrap());
        let opts = SimpleFileOptions::default();
        let model = "<m/>".repeat(5000);
        for (name, body) in [
            ("[Content_Types].xml", Some("<x/>")),
            ("3D/3dmodel.model", Some(model.as_str())),
            (CONFIG, config),
            (OBJECT_CONFIG, objects),
        ] {
            if let Some(body) = body {
                z.start_file(name, opts).unwrap();
                z.write_all(body.as_bytes()).unwrap();
            }
        }
        z.finish().unwrap();
    }

    fn entries(path: &Path) -> Vec<(String, String)> {
        let mut z = ZipArchive::new(File::open(path).unwrap()).unwrap();
        (0..z.len())
            .map(|i| {
                let mut e = z.by_index(i).unwrap();
                let mut s = String::new();
                e.read_to_string(&mut s).unwrap();
                (e.name().unwrap().into_owned(), s)
            })
            .collect()
    }

    #[test]
    fn changes_only_the_one_setting() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("fox.3mf");
        let config = "{\n    \"g\": \"G1 \\\"x\\\"; é\",\n    \"mmu_segmented_region_interlocking_depth\": \"0\",\n    \"mmu_segmented_region_max_width\": \"0\",\n    \"n\": [\"0\"]\n}";
        project(&src, Some(config), None);
        let original = fs::read(&src).unwrap();

        let done = convert(&src, 0.65).unwrap();
        assert_eq!(done.output, dir.path().join("fox_colorshell.3mf"));
        assert_eq!(done.old.as_deref(), Some("0"));
        assert!(!done.object_override);
        assert_eq!(fs::read(&src).unwrap(), original);

        let mut expected = entries(&src);
        expected[2].1 = config.replace("max_width\": \"0\"", "max_width\": \"0.65\"");
        assert_eq!(entries(&done.output), expected);
    }

    #[test]
    fn never_overwrites_and_keeps_names_tidy() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("fox.3mf");
        project(&src, Some("{\"a\": \"1\"}"), Some(KEY));
        let first = convert(&src, 0.65).unwrap();
        assert!(first.old.is_none() && first.object_override);
        let second = convert(&src, 0.8).unwrap();
        assert_eq!(file_name(&second.output), "fox_colorshell_2.3mf");
        let third = convert(&second.output, 1.0).unwrap();
        assert_eq!(file_name(&third.output), "fox_colorshell_3.3mf");
        assert_eq!(third.old.as_deref(), Some("0.8"));
        // A folder drop picks up the original only.
        assert_eq!(expand(&[dir.path().to_path_buf()]), vec![src]);
    }

    #[test]
    fn rejects_unusable_files_and_leaves_nothing_behind() {
        let dir = tempfile::tempdir().unwrap();
        let path = |n: &str| dir.path().join(n);
        fs::write(path("junk.3mf"), "junk").unwrap();
        fs::write(path("a.stl"), "x").unwrap();
        project(&path("plain.3mf"), None, None);
        project(&path("s.gcode.3mf"), Some("{}"), None);
        project(&path("broken.3mf"), Some("{oops"), None);
        for n in ["junk.3mf", "a.stl", "plain.3mf", "s.gcode.3mf", "broken.3mf", "gone.3mf"] {
            assert!(convert(&path(n), 0.65).is_err(), "{n}");
        }
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 5);
    }
}

//! Settings folder of a project, `.c64/`: one TOML file per subject, like
//! the `.idea` folder of the JetBrains IDEs. A new kind of setting gets its
//! own file here.
//!
//! - `project.toml`: name and main file;
//! - `build.toml`: assembler;
//! - `joystick.toml`: control ports;
//! - `debug.toml`: breakpoints and watches, personal to each developer, left
//!   out of Git by the `.gitignore` of the folder;
//! - `folds.toml`: folded blocks of the editor, personal too;
//! - `session.toml`: areas and tabs of the editor view, personal too.

use std::path::{Path, PathBuf};
use std::{fs, io};

use c64_i18n::tr;
use serde::Serialize;
use serde::de::DeserializeOwned;

pub const DIR: &str = ".c64";
pub const PROJECT: &str = "project.toml";
pub const BUILD: &str = "build.toml";
pub const JOYSTICK: &str = "joystick.toml";
pub const DEBUG: &str = "debug.toml";
pub const FOLDS: &str = "folds.toml";
pub const SESSION: &str = "session.toml";

const GITIGNORE: &str = "# Debugger state (breakpoints, watches), personal\n/debug.toml\n\
                         # Folded blocks of the editor, personal\n/folds.toml\n\
                         # Areas and tabs of the editor view, personal\n/session.toml\n";

pub fn file(root: &Path, name: &str) -> PathBuf {
    root.join(DIR).join(name)
}

/// Path shown in the messages: `.c64/build.toml`.
fn shown(name: &str) -> String {
    format!("{DIR}/{name}")
}

/// Creates the folder and its `.gitignore` if needed.
fn ensure(root: &Path) -> io::Result<()> {
    let dir = root.join(DIR);
    fs::create_dir_all(&dir)?;
    let ignore = dir.join(".gitignore");
    if !ignore.exists() {
        crate::safe_write::write_atomic(&ignore, GITIGNORE.as_bytes())?;
    }
    Ok(())
}

/// Reads a settings file; `None` if it does not exist.
pub fn read<T: DeserializeOwned>(root: &Path, name: &str) -> Result<Option<T>, String> {
    let shown = shown(name);
    let text = match fs::read_to_string(file(root, name)) {
        Ok(t) => t,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(tr!("Cannot read {file}: {error}", file = shown, error = e)),
    };
    toml::from_str(&text)
        .map(Some)
        .map_err(|e| tr!("Invalid {file}: {error}", file = shown, error = e))
}

/// Writes the values of a settings file. Its comments, and the keys this
/// version does not know, are kept.
pub fn write<T: Serialize>(root: &Path, name: &str, values: &T) -> Result<(), String> {
    write_with_optional(root, name, values, &[])
}

/// [`write`], where the keys `optional` that `values` leaves out (fields at
/// `None`) are removed from the file.
pub fn write_with_optional<T: Serialize>(
    root: &Path,
    name: &str,
    values: &T,
    optional: &[&str],
) -> Result<(), String> {
    let path = file(root, name);
    let new: toml_edit::DocumentMut = to_toml(values)?
        .parse()
        .map_err(|e| tr!("Cannot write the configuration: {error}", error = e))?;
    let mut doc = fs::read_to_string(&path)
        .ok()
        .and_then(|t| t.parse::<toml_edit::DocumentMut>().ok())
        .unwrap_or_default();
    for (key, item) in new.iter() {
        match (doc.get_mut(key), item.as_value()) {
            (Some(toml_edit::Item::Value(old)), Some(value)) => {
                let decor = old.decor().clone();
                *old = value.clone();
                *old.decor_mut() = decor;
            }
            _ => doc[key] = item.clone(),
        }
    }
    for key in optional {
        if !new.contains_key(key) {
            doc.remove(key);
        }
    }
    write_text(root, name, &doc.to_string())
}

/// Writes a settings file that only the IDE edits, replacing it entirely.
pub fn replace<T: Serialize>(root: &Path, name: &str, values: &T) -> Result<(), String> {
    write_text(root, name, &to_toml(values)?)
}

fn to_toml<T: Serialize>(values: &T) -> Result<String, String> {
    toml::to_string(values).map_err(|e| tr!("Cannot write the configuration: {error}", error = e))
}

fn write_text(root: &Path, name: &str, text: &str) -> Result<(), String> {
    ensure(root)
        .and_then(|()| crate::safe_write::write_atomic(&file(root, name), text.as_bytes()))
        .map_err(|e| {
            tr!(
                "Cannot write {file}: {error}",
                file = shown(name),
                error = e
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;
    use serde::Deserialize;

    #[derive(Serialize, Deserialize, PartialEq, Debug)]
    struct Values {
        name: String,
    }

    #[test]
    fn writing_keeps_comments_and_unknown_keys() {
        let tmp = TempDir::new();
        let root = &tmp.0;
        fs::create_dir(root.join(DIR)).unwrap();
        fs::write(
            file(root, PROJECT),
            "# mine\nname = \"a\" # here\nfuture = 1\n",
        )
        .unwrap();
        let values = Values { name: "b".into() };
        write(root, PROJECT, &values).unwrap();
        assert_eq!(
            fs::read_to_string(file(root, PROJECT)).unwrap(),
            "# mine\nname = \"b\" # here\nfuture = 1\n"
        );
        assert_eq!(read(root, PROJECT), Ok(Some(values)));
        assert_eq!(read::<Values>(root, BUILD), Ok(None));
        assert!(root.join(".c64/.gitignore").is_file());
    }
}

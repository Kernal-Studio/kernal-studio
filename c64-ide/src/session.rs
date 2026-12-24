//! Editor view of a project, kept in `.c64/session.toml` so that it opens as
//! it was left (decision 0040): the areas and their cuts, the tabs, the place
//! in each document.

use std::path::{Path, PathBuf};

use c64_docs::model::Target;
use serde::{Deserialize, Serialize};

use crate::areas::Shape;
use crate::project_dir;

/// Content of `session.toml`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub view: Shape<SavedArea>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedArea {
    /// The area has the commands.
    #[serde(default, skip_serializing_if = "is_false")]
    pub focused: bool,
    #[serde(default, rename = "tab", skip_serializing_if = "Vec::is_empty")]
    pub tabs: Vec<SavedTab>,
}

/// A tab: a file (`path`) or a page of the documentation (`page`).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SavedTab {
    /// Relative to the project, with `/`; absolute outside it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<Target>,
    /// The visible tab of its area.
    #[serde(default, skip_serializing_if = "is_false")]
    pub shown: bool,
    /// Line and column of the cursor, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<(usize, usize)>,
    /// Scroll position: in heights of the font for a text, which can be
    /// zoomed; in points for the documentation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scroll: Option<(f32, f32)>,
    /// Contents shown beside the page of the documentation.
    #[serde(default, skip_serializing_if = "is_false")]
    pub contents: bool,
}

fn is_false(b: &bool) -> bool {
    !b
}

impl Session {
    /// View of a project; `None` if it has none yet.
    pub fn load(root: &Path) -> Result<Option<Self>, String> {
        project_dir::read(root, project_dir::SESSION)
    }

    pub fn save(&self, root: &Path) -> Result<(), String> {
        project_dir::replace(root, project_dir::SESSION, self)
    }

    /// No tab at all.
    pub fn is_empty(&self) -> bool {
        matches!(&self.view, Shape::Area(a) if a.tabs.is_empty())
    }
}

/// Path as written in the file.
pub fn saved_path(root: &Path, path: &Path) -> String {
    match path.strip_prefix(root) {
        Ok(inside) => inside.to_string_lossy().replace('\\', "/"),
        Err(_) => path.to_string_lossy().into_owned(),
    }
}

/// File of a written path.
pub fn full_path(root: &Path, saved: &str) -> PathBuf {
    // An absolute path replaces the root.
    root.join(saved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::areas::Axis;
    use crate::project::tests::TempDir;
    use std::fs;

    fn file(path: &str) -> SavedTab {
        SavedTab {
            path: Some(path.into()),
            ..Default::default()
        }
    }

    #[test]
    fn the_view_is_kept_with_the_project() {
        let tmp = TempDir::new();
        assert_eq!(Session::load(&tmp.0), Ok(None));
        let left = SavedArea {
            focused: false,
            tabs: vec![
                file("lib/a.asm"),
                SavedTab {
                    shown: true,
                    cursor: Some((12, 3)),
                    scroll: Some((0.0, 41.5)),
                    ..file("main.asm")
                },
            ],
        };
        let help = SavedArea {
            focused: true,
            tabs: vec![SavedTab {
                page: Some(Target::new("6510", "lda")),
                shown: true,
                contents: true,
                ..Default::default()
            }],
        };
        let below = SavedArea {
            focused: false,
            tabs: vec![file("main.asm")],
        };
        let session = Session {
            view: Shape::Cut {
                axis: Axis::Horizontal,
                ratio: 0.3,
                halves: Box::new([
                    Shape::Area(left),
                    Shape::Cut {
                        axis: Axis::Vertical,
                        ratio: 0.75,
                        halves: Box::new([Shape::Area(help), Shape::Area(below)]),
                    },
                ]),
            },
        };
        session.save(&tmp.0).unwrap();
        assert_eq!(Session::load(&tmp.0), Ok(Some(session)));
        let ignored = fs::read_to_string(tmp.0.join(".c64/.gitignore")).unwrap();
        assert!(ignored.contains("/session.toml"));
    }

    #[test]
    fn a_view_without_tabs() {
        let tmp = TempDir::new();
        let session = Session {
            view: Shape::Area(SavedArea::default()),
        };
        assert!(session.is_empty());
        session.save(&tmp.0).unwrap();
        assert_eq!(Session::load(&tmp.0), Ok(Some(session)));
    }

    #[test]
    fn unreadable_file_is_reported() {
        let tmp = TempDir::new();
        fs::create_dir(tmp.0.join(".c64")).unwrap();
        fs::write(tmp.0.join(".c64/session.toml"), "view = 3").unwrap();
        assert!(Session::load(&tmp.0).is_err());
    }

    #[test]
    fn paths_outside_the_project_are_absolute() {
        let tmp = TempDir::new();
        let root = &tmp.0;
        for (path, saved) in [
            (root.join("lib").join("a.asm"), Some("lib/a.asm")),
            (std::env::temp_dir().join("b.asm"), None),
        ] {
            let text = saved_path(root, &path);
            assert!(saved.is_none_or(|s| s == text));
            assert_eq!(full_path(root, &text), path);
        }
    }
}

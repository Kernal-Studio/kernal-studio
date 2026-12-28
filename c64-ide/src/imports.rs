//! Files named by the assembler sources of a project (`#import`, `#importif`,
//! `.import`, `LoadBinary(…)` and the like; `.include`, `.binary` for 64tass, `!source`, `!binary` for ACME): their paths follow a file or a
//! folder that is renamed or moved (decision 0038).

use std::path::{Path, PathBuf};

use crate::highlight::{Language, TokenKind, acme};

/// A file or a folder renamed or moved: (old path, new path).
pub type Renamed = (PathBuf, PathBuf);

/// `text`, the source `file` (its path after the renaming), with the paths it
/// names updated, and how many were. A path is looked up from the folder of
/// the source, then from that of the `main` file, where KickAss runs (64tass
/// only knows the first, ACME the second). `None` if nothing changes.
pub fn update(
    language: Language,
    text: &str,
    file: &Path,
    main: Option<&Path>,
    renamed: &[Renamed],
) -> Option<(String, usize)> {
    let main = main.filter(|_| language != Language::Tass);
    let own = (language != Language::Acme || main.is_none()).then_some(file);
    let bases: Vec<Base> = [own, main]
        .into_iter()
        .flatten()
        .filter_map(|source| {
            Some(Base {
                old: before(source, renamed).parent()?.to_path_buf(),
                new: source.parent()?.to_path_buf(),
            })
        })
        .collect();
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut count = 0;
    for token in language.tokenize(text) {
        if token.kind != TokenKind::String {
            continue;
        }
        let line = text[..token.range.start].rfind('\n').map_or(0, |i| i + 1);
        let before = &text[line..token.range.start];
        let is_file = match language {
            Language::Tass => tass_names_a_file(before),
            Language::Acme => acme_names_a_file(before),
            _ => names_a_file(before),
        };
        if !is_file {
            continue;
        }
        let literal = &text[token.range.clone()];
        let quote = if literal.starts_with('\'') { '\'' } else { '"' };
        let (Some(open), Some(close)) = (literal.find(quote), literal.rfind(quote)) else {
            continue;
        };
        if open == close {
            continue;
        }
        if let Some(new) = follow(&literal[open + 1..close], &bases, renamed) {
            out.push_str(&text[copied..token.range.start + open + 1]);
            out.push_str(&new);
            copied = token.range.start + close;
            count += 1;
        }
    }
    out.push_str(&text[copied..]);
    (count > 0).then_some((out, count))
}

/// Does a string after `line`, the start of its line, name a file to read?
fn names_a_file(line: &str) -> bool {
    let line = line.trim();
    let after = |directive: &str| {
        line.rfind(directive)
            .map(|i| &line[i + directive.len()..])
            .filter(|rest| rest.is_empty() || rest.starts_with(char::is_whitespace))
    };
    if after("#import").is_some_and(|rest| rest.trim().is_empty()) {
        return true;
    }
    // A condition comes first.
    if after("#importif").is_some_and(|rest| !rest.contains('"')) {
        return true;
    }
    // `.import binary`, `c64`, `text` or `source`.
    if after(".import").is_some_and(|rest| rest.trim().chars().all(|c| c.is_ascii_alphanumeric())) {
        return true;
    }
    line.strip_suffix('(').is_some_and(|call| {
        let call = call.trim_end();
        let name = call
            .rfind(|c: char| !c.is_ascii_alphanumeric())
            .map_or(call, |i| &call[i + 1..]);
        ["LoadBinary", "LoadPicture", "LoadSid"].contains(&name)
    })
}

/// [`names_a_file`] in a 64tass source.
fn tass_names_a_file(line: &str) -> bool {
    let line = line.trim_end().to_ascii_lowercase();
    if let Some(call) = line.strip_suffix('(') {
        let name = call.trim_end().strip_suffix("binary");
        return name.is_some_and(|b| !b.ends_with(|c: char| c.is_alphanumeric() || c == '_'));
    }
    let directive = line.split_whitespace().next_back().unwrap_or("");
    [".include", ".binclude", ".binary"].contains(&directive)
}

/// [`names_a_file`] in an ACME source.
fn acme_names_a_file(line: &str) -> bool {
    let directive = line.split_whitespace().next_back().unwrap_or("");
    acme::FILE_DIRECTIVES
        .iter()
        .any(|d| directive.eq_ignore_ascii_case(d))
}

/// Folder from which paths are followed, before and after the renaming.
struct Base {
    old: PathBuf,
    new: PathBuf,
}

/// Path of a file before the renaming.
fn before(path: &Path, renamed: &[Renamed]) -> PathBuf {
    renamed
        .iter()
        .find_map(|(from, to)| crate::project::moved_path(path, to, from))
        .unwrap_or_else(|| path.to_path_buf())
}

/// `path`, written in a source, as it is to be written now; `None` if it
/// stays.
fn follow(path: &str, bases: &[Base], renamed: &[Renamed]) -> Option<String> {
    for base in bases {
        let (edited, old) = walk(path, &base.old, renamed);
        let target = renamed
            .iter()
            .find_map(|(from, to)| crate::project::moved_path(&old, from, to))
            .unwrap_or(old);
        if !target.exists() {
            continue;
        }
        let leads = |path: &str| walk(path, &base.new, &[]).1 == target;
        return if leads(path) {
            None
        } else if leads(&edited) {
            // Renamed where it is: the rest stays as it was written.
            Some(edited)
        } else if is_absolute(path) {
            Some(target.to_string_lossy().into_owned())
        } else {
            let new = relative(&base.new, &target)?;
            let dot = path.starts_with("./") && !new.starts_with("../");
            Some(if dot { format!("./{new}") } else { new })
        };
    }
    None
}

fn is_separator(c: char) -> bool {
    c == '/' || cfg!(windows) && c == '\\'
}

fn is_absolute(path: &str) -> bool {
    path.starts_with(is_separator) || Path::new(path).is_absolute()
}

/// Path of `target` from the folder `dir`, with `/`; `None` if they have
/// nothing in common (two Windows drives).
pub fn relative(dir: &Path, target: &Path) -> Option<String> {
    let common = dir
        .components()
        .zip(target.components())
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return None;
    }
    let up = dir.components().skip(common).map(|_| "..".to_owned());
    let down = target
        .components()
        .skip(common)
        .map(|c| c.as_os_str().to_string_lossy().into_owned());
    Some(up.chain(down).collect::<Vec<_>>().join("/"))
}

/// Follows `path` from `base`: the path with the names that changed replaced,
/// the rest as it was written, and what the path leads to.
fn walk(path: &str, base: &Path, renamed: &[Renamed]) -> (String, PathBuf) {
    let mut at = if path.starts_with(is_separator) {
        PathBuf::from("/")
    } else {
        base.to_path_buf()
    };
    let mut new = String::new();
    for part in path.split_inclusive(is_separator) {
        let name = part.trim_end_matches(is_separator);
        match name {
            "" | "." => new.push_str(part),
            ".." => {
                at.pop();
                new.push_str(part);
            }
            _ => {
                // An absolute Windows path starts again from its drive.
                if name.ends_with(':') {
                    at.push(format!("{name}/"));
                } else {
                    at.push(name);
                }
                let to = renamed.iter().find(|(from, _)| *from == at);
                match to.and_then(|(_, to)| to.file_name()) {
                    Some(to) => {
                        new.push_str(&to.to_string_lossy());
                        new.push_str(&part[name.len()..]);
                    }
                    None => new.push_str(part),
                }
            }
        }
    }
    (new, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project::tests::TempDir;

    fn project(files: &[&str]) -> TempDir {
        let tmp = TempDir::new();
        for file in files {
            let path = tmp.0.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, "").unwrap();
        }
        tmp
    }

    #[test]
    fn every_kind_of_import_follows_a_renamed_file() {
        // The disk as it is after the renaming.
        let tmp = project(&[
            "main.asm",
            "assets/ship.sprites.asm",
            "assets/ship.sprites.bin",
        ]);
        let renamed = |ext: &str| {
            (
                tmp.0.join(format!("assets/hector.sprites{ext}")),
                tmp.0.join(format!("assets/ship.sprites{ext}")),
            )
        };
        let renamed = [renamed(""), renamed(".asm"), renamed(".bin")];
        let text = "#import \"assets/hector.sprites.asm\" // hector.sprites.asm\n\
             // #import \"assets/hector.sprites.asm\"\n\
             #importif !A && B \"./assets/hector.sprites.asm\"\n\
             é: .import binary \"assets/../assets/hector.sprites.bin\", 2\n\
             .var a = LoadBinary( \"assets/hector.sprites.bin\", BF_FLI)\n\
             .text \"assets/hector.sprites.bin\"\n\
             .import binary \"assets/other.bin\"\n\
             .import binary \"hector.sprites.bin\"\n";
        let (new, count) = update(
            Language::KickAss,
            text,
            &tmp.0.join("main.asm"),
            None,
            &renamed,
        )
        .unwrap();
        assert_eq!(count, 4);
        assert_eq!(
            new,
            "#import \"assets/ship.sprites.asm\" // hector.sprites.asm\n\
             // #import \"assets/hector.sprites.asm\"\n\
             #importif !A && B \"./assets/ship.sprites.asm\"\n\
             é: .import binary \"assets/../assets/ship.sprites.bin\", 2\n\
             .var a = LoadBinary( \"assets/ship.sprites.bin\", BF_FLI)\n\
             .text \"assets/hector.sprites.bin\"\n\
             .import binary \"assets/other.bin\"\n\
             .import binary \"hector.sprites.bin\"\n"
        );
        assert_eq!(
            update(
                Language::KickAss,
                &new,
                &tmp.0.join("main.asm"),
                None,
                &renamed
            ),
            None
        );
    }

    #[test]
    fn a_renamed_folder_is_followed_from_inside_and_outside() {
        let tmp = project(&["main.asm", "code/a.asm", "code/b.asm", "data/x.bin"]);
        let renamed = [(tmp.0.join("lib"), tmp.0.join("code"))];
        let (new, _) = update(
            Language::KickAss,
            "#import \"lib/a.asm\"",
            &tmp.0.join("main.asm"),
            None,
            &renamed,
        )
        .unwrap();
        assert_eq!(new, "#import \"code/a.asm\"");
        // From a source of the folder: only a path that goes out and back.
        let text = "#import \"b.asm\"\n#import \"../lib/b.asm\"\n.import binary \"../data/x.bin\"";
        let (new, count) = update(
            Language::KickAss,
            text,
            &tmp.0.join("code/a.asm"),
            None,
            &renamed,
        )
        .unwrap();
        assert_eq!(count, 1);
        assert_eq!(new, text.replace("../lib/", "../code/"));
    }

    #[test]
    fn the_folder_of_the_source_comes_before_that_of_the_main_file() {
        let tmp = project(&["main.asm", "new.bin", "lib/a.asm"]);
        let renamed = [(tmp.0.join("old.bin"), tmp.0.join("new.bin"))];
        let source = tmp.0.join("lib/a.asm");
        let main = tmp.0.join("main.asm");
        let text = ".import binary \"old.bin\"";
        assert_eq!(
            update(Language::KickAss, text, &source, None, &renamed),
            None
        );
        let (new, _) = update(Language::KickAss, text, &source, Some(&main), &renamed).unwrap();
        assert_eq!(new, ".import binary \"new.bin\"");
        // An absolute path stays absolute.
        let quoted = |name: &str| format!("#import \"{}\"", tmp.0.join(name).display());
        let (new, _) = update(
            Language::KickAss,
            &quoted("old.bin"),
            &source,
            None,
            &renamed,
        )
        .unwrap();
        assert_eq!(new, quoted("new.bin"));
        // Another file of the same name, next to the source.
        std::fs::write(tmp.0.join("lib/old.bin"), "").unwrap();
        assert_eq!(
            update(Language::KickAss, text, &source, Some(&main), &renamed),
            None
        );
    }

    #[test]
    fn a_moved_file_is_followed() {
        // `ship.bin` goes from the root to `data`, `b.asm` from `lib` to it.
        let tmp = project(&[
            "main.asm",
            "data/ship.bin",
            "lib/a.asm",
            "data/b.asm",
            "lib/c.bin",
        ]);
        let moved = |from: &str, to: &str| (tmp.0.join(from), tmp.0.join(to));
        let asset = [moved("ship.bin", "data/ship.bin")];
        let source = [moved("lib/b.asm", "data/b.asm")];
        let new = |text: &str, file: &str, renamed: &[Renamed]| {
            let main = tmp.0.join("main.asm");
            let text = format!("#import \"{text}\"");
            let new = update(
                Language::KickAss,
                &text,
                &tmp.0.join(file),
                Some(&main),
                renamed,
            )?
            .0;
            Some(new.split('"').nth(1).unwrap().to_owned())
        };
        assert_eq!(
            new("ship.bin", "main.asm", &asset).unwrap(),
            "data/ship.bin"
        );
        assert_eq!(
            new("./ship.bin", "main.asm", &asset).unwrap(),
            "./data/ship.bin"
        );
        assert_eq!(
            new("../ship.bin", "lib/a.asm", &asset).unwrap(),
            "../data/ship.bin"
        );
        // Found from the folder of the main file, and still so.
        assert_eq!(
            new("ship.bin", "lib/a.asm", &asset).unwrap(),
            "data/ship.bin"
        );
        assert_eq!(new("lib/c.bin", "main.asm", &asset), None);

        // The paths inside a moved source, and those that name it.
        assert_eq!(new("c.bin", "data/b.asm", &source).unwrap(), "../lib/c.bin");
        assert_eq!(new("a.asm", "data/b.asm", &source).unwrap(), "../lib/a.asm");
        assert_eq!(new("../main.asm", "data/b.asm", &source), None);
        assert_eq!(new("../data/ship.bin", "data/b.asm", &source), None);
        assert_eq!(new("b.asm", "lib/a.asm", &source).unwrap(), "../data/b.asm");
        assert_eq!(new("gone.asm", "data/b.asm", &source), None);
    }

    #[test]
    fn a_moved_main_file_or_folder_is_followed() {
        let tmp = project(&[
            "src/main.asm",
            "gfx/a.bin",
            "code/lib/a.asm",
            "code/lib/b.asm",
        ]);
        let main = tmp.0.join("src/main.asm");
        let renamed = [(tmp.0.join("main.asm"), main.clone())];
        let text = "#import \"code/lib/a.asm\"\n.import binary \"gfx/a.bin\"";
        let (new, count) = update(Language::KickAss, text, &main, Some(&main), &renamed).unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            new,
            "#import \"../code/lib/a.asm\"\n.import binary \"../gfx/a.bin\""
        );
        // KickAss runs in the folder of the main file.
        let library = tmp.0.join("code/lib/a.asm");
        let text = ".import binary \"gfx/a.bin\"";
        let (new, _) = update(Language::KickAss, text, &library, Some(&main), &renamed).unwrap();
        assert_eq!(new, ".import binary \"../gfx/a.bin\"");

        let renamed = [(tmp.0.join("lib"), tmp.0.join("code/lib"))];
        let text = "#import \"b.asm\"\n.import binary \"../gfx/a.bin\"";
        let (new, count) = update(Language::KickAss, text, &library, None, &renamed).unwrap();
        assert_eq!(count, 1);
        assert_eq!(new, "#import \"b.asm\"\n.import binary \"../../gfx/a.bin\"");
    }

    #[test]
    fn a_64tass_source_follows_a_renamed_file() {
        let tmp = project(&["main.asm", "data/new.asm", "data/new.bin"]);
        let moved = |ext: &str| {
            let path = |name: &str| tmp.0.join(format!("{name}.{ext}"));
            (path("data/old"), path("data/new"))
        };
        let renamed = [moved("asm"), moved("bin")];
        let text = "        .include \"data/old.asm\" ; data/old.asm\nx .BINARY 'data/old.bin', 2\n\
                    a = binary(\"data/old.bin\")\n .text \"data/old.bin\"\n;.include \"data/old.asm\"\n\
                    lib .binclude \"data/old.asm\"\n";
        let main = tmp.0.join("main.asm");
        let (new, count) = update(Language::Tass, text, &main, None, &renamed).unwrap();
        assert_eq!(count, 4);
        assert_eq!(
            new,
            "        .include \"data/new.asm\" ; data/old.asm\nx .BINARY 'data/new.bin', 2\n\
             a = binary(\"data/new.bin\")\n .text \"data/old.bin\"\n;.include \"data/old.asm\"\n\
             lib .binclude \"data/new.asm\"\n"
        );
    }

    /// ACME looks for every file from the folder of the main one.
    #[test]
    fn an_acme_source_follows_a_renamed_file() {
        let tmp = project(&["main.a", "lib/x.a", "data/new.a", "data/new.bin"]);
        let moved = |ext: &str| {
            let path = |name: &str| tmp.0.join(format!("{name}.{ext}"));
            (path("data/old"), path("data/new"))
        };
        let renamed = [moved("a"), moved("bin")];
        let text = "\t!source \"data/old.a\" ; data/old.a\nx !BIN \"data/old.bin\", 2\n\
                    !text \"data/old.bin\"\n!src \"../data/old.a\"\n";
        let main = tmp.0.join("main.a");
        let lib = tmp.0.join("lib/x.a");
        let (new, count) = update(Language::Acme, text, &lib, Some(&main), &renamed).unwrap();
        assert_eq!(count, 2);
        assert_eq!(
            new,
            "\t!source \"data/new.a\" ; data/old.a\nx !BIN \"data/new.bin\", 2\n\
             !text \"data/old.bin\"\n!src \"../data/old.a\"\n"
        );
    }
}

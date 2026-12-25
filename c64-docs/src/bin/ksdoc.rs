//! `ksdoc`: builds and checks Kernal Studio documentation packs.
//!
//! ```text
//! ksdoc build <source folder>… -o <output folder> [--previous <folder>]
//!                                         (also writes index.toml)
//! ksdoc index <folder>
//! ksdoc decompile <pack>… -o <folder of sources>   (inverse of build)
//! ksdoc hugo <source folder>… -o <content folder of a Hugo site>
//! ksdoc check <pack>…        (links within and between the packs given)
//! ksdoc show <pack>
//! ```
//!
//! `build` numbers the version of each pack: the number of the pack of the
//! same name in the previous folder (by default the output folder) when the
//! content did not change, the next one otherwise.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use c64_docs::{authored, decompile, hugo, pack};

fn usage() -> ExitCode {
    eprintln!(
        "usage:\n  ksdoc build <source folder>... -o <output folder> [--previous <folder>]\n  \
         ksdoc index <folder>\n  \
         ksdoc decompile <pack>... -o <folder of sources>\n  \
         ksdoc hugo <source folder>... -o <content folder of a Hugo site>\n  \
         ksdoc check <pack>...\n  ksdoc show <pack>"
    );
    ExitCode::from(2)
}

/// Arguments: paths, `-o <dir>` and `--previous <dir>`.
struct Options {
    paths: Vec<PathBuf>,
    out: Option<PathBuf>,
    previous: Option<PathBuf>,
}

fn options(args: &[String]) -> Option<Options> {
    let mut o = Options {
        paths: Vec::new(),
        out: None,
        previous: None,
    };
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "-o" | "--output" => o.out = Some(PathBuf::from(it.next()?)),
            "--previous" => o.previous = Some(PathBuf::from(it.next()?)),
            _ => o.paths.push(PathBuf::from(a)),
        }
    }
    Some(o)
}

/// The pack of the same name in a folder, if it can be read.
fn previous_pack(dir: &Path, p: &pack::Pack) -> Option<pack::Pack> {
    let bytes = std::fs::read(dir.join(p.manifest.file_name())).ok()?;
    pack::read(&bytes).ok()
}

fn save(p: &pack::Pack, out: &Path) -> Result<(), String> {
    std::fs::create_dir_all(out).map_err(|e| format!("{}: {e}", out.display()))?;
    let path = out.join(p.manifest.file_name());
    let bytes = pack::write(p)?;
    std::fs::write(&path, &bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{} ({} bytes)", path.display(), bytes.len());
    Ok(())
}

/// Writes `index.toml`, the list of the packs of a folder.
fn write_index(dir: &Path) -> Result<(), String> {
    let listing = c64_docs::listing::Listing::of_folder(dir)?;
    let path = dir.join(c64_docs::listing::FILE);
    std::fs::write(&path, listing.to_toml()).map_err(|e| format!("{}: {e}", path.display()))?;
    println!("{} ({} packs)", path.display(), listing.packs.len());
    Ok(())
}

fn describe(p: &pack::Pack) {
    let m = &p.manifest;
    println!("{} [{}] {}", m.id, m.lang, m.title);
    if let Some(manual) = &p.manual {
        println!("  manual: {} sections", manual.sections.len());
    }
    if !p.images.is_empty() {
        println!("  images: {}", p.images.len());
    }
    if let Some(memory) = &p.memory {
        println!(
            "  memory: {} regions, {} locations",
            memory.regions.len(),
            memory.locations.len()
        );
    }
    if let Some(k) = &p.keywords {
        println!("  keywords: {} ({})", k.keywords.len(), k.language);
    }
    if let Some(set) = &p.instructions {
        let opcodes: usize = set.instructions.iter().map(|i| i.opcodes.len()).sum();
        println!(
            "  instructions: {} ({}), {opcodes} opcodes",
            set.instructions.len(),
            set.cpu
        );
    }
    if !m.version.is_empty() {
        println!("  version: {}", m.version);
    }
    println!(
        "  source: {:?}, redistributable: {}",
        m.source, m.redistributable
    );
}

fn run(command: &str, args: &[String]) -> Result<(), String> {
    let Some(Options {
        paths,
        out,
        previous,
    }) = options(args)
    else {
        return Err("missing value after an option".into());
    };
    match command {
        "build" => {
            let out = out.ok_or("missing -o <output folder>")?;
            let previous = previous.unwrap_or_else(|| out.clone());
            for dir in &paths {
                for mut p in authored::build(dir)? {
                    let old = previous_pack(&previous, &p);
                    p.manifest.version = c64_docs::listing::next_version(&p, old.as_ref());
                    // Same content: same file, whatever the version of the tool.
                    if let Some(old) = old.filter(|o| o.manifest.version == p.manifest.version) {
                        p.manifest.generator = old.manifest.generator;
                    }
                    save(&p, &out)?;
                }
            }
            write_index(&out)?;
        }
        "index" => {
            let [dir] = paths.as_slice() else {
                return Err("one folder expected".into());
            };
            write_index(dir)?;
        }
        "decompile" => {
            let out = out.ok_or("missing -o <folder of sources>")?;
            let mut documents = std::collections::BTreeMap::<String, Vec<pack::Pack>>::new();
            for path in &paths {
                let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
                let p = pack::read(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                documents.entry(p.manifest.id.clone()).or_default().push(p);
            }
            for (id, packs) in &documents {
                let dir = out.join(id);
                // Never overwrite sources: they may have been corrected.
                if dir.exists() {
                    return Err(format!("{} already exists", dir.display()));
                }
                let files = decompile::decompile(packs).map_err(|e| format!("{id}: {e}"))?;
                for (path, data) in &files {
                    let path = dir.join(path);
                    let parent = path.parent().unwrap_or(&dir);
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("{}: {e}", parent.display()))?;
                    std::fs::write(&path, data).map_err(|e| format!("{}: {e}", path.display()))?;
                }
                println!("{} ({} files)", dir.display(), files.len());
            }
        }
        "hugo" => {
            let out = out.ok_or("missing -o <content folder of a Hugo site>")?;
            let mut packs = Vec::new();
            for dir in &paths {
                packs.extend(authored::build(dir)?);
            }
            for folder in hugo::export(&packs)? {
                let count = folder.files.len();
                let dir = folder.write(&out)?;
                println!("{} ({count} files)", dir.display());
            }
        }
        "check" | "show" => {
            let mut packs = Vec::new();
            for path in &paths {
                let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
                let p = pack::read(&bytes).map_err(|e| format!("{}: {e}", path.display()))?;
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                if name != p.manifest.file_name() {
                    return Err(format!(
                        "{}: should be named {}",
                        path.display(),
                        p.manifest.file_name()
                    ));
                }
                describe(&p);
                packs.push((path, c64_docs::generated::manual(&p)));
            }
            // Links are checked against every pack given, so checking a
            // whole folder also checks the links between its documents.
            let manuals: Vec<_> = packs.iter().map(|(_, m)| m.clone()).collect();
            for (path, manual) in &packs {
                let broken = c64_docs::links::broken(manual, &manuals);
                if !broken.is_empty() {
                    let broken: Vec<String> = broken.iter().map(|t| t.to_string()).collect();
                    return Err(format!(
                        "{}: broken links: {}",
                        path.display(),
                        broken.join(", ")
                    ));
                }
            }
        }
        _ => return Err(format!("unknown command {command}")),
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = args.split_first() else {
        return usage();
    };
    if command == "-h" || command == "--help" || command == "help" {
        return usage();
    }
    match run(command, rest) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("ksdoc: {e}");
            ExitCode::FAILURE
        }
    }
}

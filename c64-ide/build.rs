//! Gives the program its commit and whether it is a release (decision 0004), and the
//! Windows program its icon and version information.

use std::path::Path;
use std::process::Command;

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../packaging/windows/kernal-studio.ico");
    for var in [
        "KERNAL_STUDIO_COMMIT",
        "KERNAL_STUDIO_TAG",
        "GITHUB_REF_TYPE",
        "GITHUB_REF_NAME",
    ] {
        println!("cargo::rerun-if-env-changed={var}");
    }
    // Run again when HEAD moves or a tag is made (only files that exist: a missing
    // one would rebuild every time).
    let git = Path::new("../.git");
    if git.is_dir() {
        for file in ["HEAD", "packed-refs", "refs/tags"] {
            if git.join(file).exists() {
                println!("cargo::rerun-if-changed=../.git/{file}");
            }
        }
        if let Some(head) = git_output(&["symbolic-ref", "-q", "HEAD"])
            && git.join(&head).exists()
        {
            println!("cargo::rerun-if-changed=../.git/{head}");
        }
    }

    let commit = env("KERNAL_STUDIO_COMMIT")
        .or_else(|| git_output(&["rev-parse", "--short=7", "HEAD"]))
        .unwrap_or_default();
    let tag = env("KERNAL_STUDIO_TAG")
        .or_else(|| {
            (env("GITHUB_REF_TYPE").as_deref() == Some("tag"))
                .then(|| env("GITHUB_REF_NAME"))
                .flatten()
        })
        .or_else(|| git_output(&["describe", "--exact-match", "--tags", "HEAD"]));
    let version = std::env::var("CARGO_PKG_VERSION").expect("CARGO_PKG_VERSION");
    let release = tag.as_deref() == Some(format!("v{version}").as_str());
    println!("cargo::rustc-env=KERNAL_STUDIO_COMMIT={commit}");
    println!(
        "cargo::rustc-env=KERNAL_STUDIO_RELEASE={}",
        if release { "1" } else { "" }
    );

    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../packaging/windows/kernal-studio.ico")
        .set("ProductName", "Kernal Studio")
        .set("FileDescription", "Kernal Studio")
        .set("OriginalFilename", "kernal-studio.exe")
        .compile()
        .expect("Windows resources");
}

fn env(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// Output of a Git command, `None` if Git is missing or fails.
fn git_output(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    let text = String::from_utf8(out.stdout).ok()?.trim().to_owned();
    (out.status.success() && !text.is_empty()).then_some(text)
}

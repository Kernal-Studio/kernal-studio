//! Version of the running IDE and the check for a newer release (decision 0004).

use crate::update::Program;
use c64_i18n::tr;
use std::sync::mpsc;
use std::time::Duration;

/// Version of the workspace: the next release, or this one for a release build.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Short commit the program was built from, empty without Git.
pub const COMMIT: &str = env!("KERNAL_STUDIO_COMMIT");
/// Built from the tag `v` + [`VERSION`].
pub const RELEASE: bool = !env!("KERNAL_STUDIO_RELEASE").is_empty();

/// Repository whose GitHub releases are the published versions.
pub const REPOSITORY: &str = "https://github.com/Kernal-Studio/kernal-studio";
const LATEST_RELEASE: &str =
    "https://api.github.com/repos/Kernal-Studio/kernal-studio/releases/latest";

/// Version shown to the user: `0.2.0`, or `0.2.0-dev+314c2c0` for a build that is not the
/// release.
pub fn text() -> String {
    shown(VERSION, COMMIT, RELEASE)
}

fn shown(version: &str, commit: &str, release: bool) -> String {
    match (release, commit.is_empty()) {
        (true, _) => version.to_owned(),
        (false, true) => format!("{version}-dev"),
        (false, false) => format!("{version}-dev+{commit}"),
    }
}

/// A version as semantic versioning orders it: numbers, then a release comes after its
/// pre-releases (`0.2.0-dev` < `0.2.0`). Build metadata (`+…`) is ignored.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    numbers: [u64; 3],
    /// No pre-release part: sorts after any pre-release of the same numbers.
    final_release: bool,
    pre: String,
}

impl Version {
    /// Reads `1.2.3`, `v1.2.3`, `1.2.3-dev`, `1.2.3-dev+abc`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix('v').unwrap_or(text);
        let text = text.split('+').next()?;
        let (core, pre) = match text.split_once('-') {
            Some((core, pre)) if !pre.is_empty() => (core, pre),
            Some(_) => return None,
            None => (text, ""),
        };
        let mut numbers = [0; 3];
        let mut parts = core.split('.');
        for n in &mut numbers {
            *n = parts.next()?.parse().ok()?;
        }
        if parts.next().is_some() {
            return None;
        }
        Some(Self {
            numbers,
            final_release: pre.is_empty(),
            pre: pre.to_owned(),
        })
    }

    pub fn running() -> Self {
        Self::parse(&text()).expect("the workspace version follows semantic versioning")
    }
}

/// A file of a release, to download.
#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    pub url: String,
    pub sha256: String,
    pub size: u64,
}

/// Answer of the update check.
#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    UpToDate,
    /// A newer release: its version and the page to get it.
    Newer {
        version: String,
        page: String,
        /// The package for the running program, if this release has one.
        package: Option<Package>,
    },
    /// The repository has no published release yet.
    NoRelease,
    Failed(String),
}

/// What the latest release means for the running version; `program` when it can be updated.
fn compare(running: &Version, release: Release, program: Option<&Program>) -> Update {
    let tag = release.tag_name.as_str();
    match Version::parse(tag) {
        Some(latest) if latest > *running => {
            let version = tag.strip_prefix('v').unwrap_or(tag).to_owned();
            let package = program.and_then(|p| package(&release.assets, &p.package_name(&version)));
            Update::Newer {
                version,
                page: release.html_url,
                package,
            }
        }
        Some(_) => Update::UpToDate,
        None => Update::Failed(tr!(
            "The version number of the latest release is not recognised: {tag}",
            tag = tag
        )),
    }
}

#[derive(serde::Deserialize)]
struct Release {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    assets: Vec<Asset>,
}

#[derive(serde::Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: u64,
    /// `sha256:…`, computed by GitHub when the file was sent.
    digest: Option<String>,
}

/// The file called `name`, provided it can be checked and comes from the repository.
fn package(assets: &[Asset], name: &str) -> Option<Package> {
    let asset = assets.iter().find(|a| a.name == name)?;
    asset
        .browser_download_url
        .strip_prefix(REPOSITORY)?
        .strip_prefix("/releases/download/")?;
    Some(Package {
        url: asset.browser_download_url.clone(),
        sha256: asset.digest.as_ref()?.strip_prefix("sha256:")?.to_owned(),
        size: asset.size,
    })
}

/// Asks GitHub for the latest release, in a thread; `wake` is called with the answer.
pub fn check(wake: impl Fn() + Send + 'static) -> mpsc::Receiver<Update> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(latest());
        wake();
    });
    rx
}

fn latest() -> Update {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .https_only(true)
        .http_status_as_error(false)
        .build()
        .into();
    let response = agent
        .get(LATEST_RELEASE)
        .header("Accept", "application/vnd.github+json")
        .header("User-Agent", "Kernal-Studio")
        .call();
    let mut response = match response {
        Ok(r) => r,
        Err(e) => return Update::Failed(tr!("Cannot reach GitHub: {error}", error = e)),
    };
    match response.status().as_u16() {
        200 => {}
        404 => return Update::NoRelease,
        code => {
            return Update::Failed(tr!("GitHub returned the error {code}.", code = code));
        }
    }
    let body = match response
        .body_mut()
        .with_config()
        .limit(1 << 20)
        .read_to_vec()
    {
        Ok(b) => b,
        Err(e) => return Update::Failed(tr!("Cannot reach GitHub: {error}", error = e)),
    };
    match serde_json::from_slice::<Release>(&body) {
        Ok(r) => compare(&Version::running(), r, Program::running().as_ref()),
        Err(e) => Update::Failed(tr!("Unexpected response from GitHub: {error}", error = e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn shown_versions() {
        assert_eq!(shown("0.2.0", "314c2c0", true), "0.2.0");
        assert_eq!(shown("0.2.0", "314c2c0", false), "0.2.0-dev+314c2c0");
        assert_eq!(shown("0.2.0", "", false), "0.2.0-dev");
        assert!(Version::parse(&text()).is_some());
    }

    #[test]
    fn versions_are_ordered_like_semantic_versioning() {
        assert!(v("0.2.0-dev+abc") < v("0.2.0"));
        assert!(v("0.1.0") < v("0.2.0-dev"));
        assert!(v("0.1.9") < v("0.1.10"));
        assert!(v("0.9.0") < v("1.0.0"));
        assert_eq!(v("v0.2.0"), v("0.2.0+abc"));
        for bad in ["", "1.2", "1.2.3.4", "1.x.3", "1.2.3-", "beta"] {
            assert_eq!(Version::parse(bad), None, "{bad}");
        }
    }

    fn release(tag: &str) -> Release {
        let name = Program::AppImage("k".into()).package_name("0.2.0");
        Release {
            tag_name: tag.into(),
            html_url: "https://example.org/r".into(),
            assets: vec![Asset {
                browser_download_url: format!("{REPOSITORY}/releases/download/v0.2.0/{name}"),
                name,
                size: 12,
                digest: Some("sha256:ab".into()),
            }],
        }
    }

    #[test]
    fn latest_release_against_the_running_one() {
        let compare = |running: &str, tag: &str| compare(&v(running), release(tag), None);
        assert_eq!(
            compare("0.2.0-dev+abc", "v0.2.0"),
            Update::Newer {
                version: "0.2.0".into(),
                page: "https://example.org/r".into(),
                package: None,
            }
        );
        assert_eq!(compare("0.2.0", "v0.2.0"), Update::UpToDate);
        assert_eq!(compare("0.3.0-dev", "v0.2.0"), Update::UpToDate);
        assert!(matches!(compare("0.2.0", "nightly"), Update::Failed(_)));
    }

    #[test]
    fn package_of_the_running_program() {
        let found = |program: Program, change: fn(&mut Asset)| {
            let mut release = release("v0.2.0");
            change(&mut release.assets[0]);
            match compare(&v("0.1.0"), release, Some(&program)) {
                Update::Newer { package, .. } => package,
                other => panic!("{other:?}"),
            }
        };
        let appimage = || Program::AppImage("k".into());
        let package = found(appimage(), |_| ()).unwrap();
        assert_eq!((package.sha256.as_str(), package.size), ("ab", 12));
        assert_eq!(found(Program::Windows("k".into()), |_| ()), None);
        assert_eq!(found(appimage(), |a| a.digest = None), None);
        let elsewhere = |a: &mut Asset| a.browser_download_url = "https://example.org/k".into();
        assert_eq!(found(appimage(), elsewhere), None);
    }

    /// Asks the real GitHub API (network).
    #[test]
    #[ignore]
    fn real_latest_release() {
        let update = latest();
        assert!(!matches!(update, Update::Failed(_)), "{update:?}");
    }
}

//! New Koi releases: which one is the latest, whether to tell the user about
//! it, and installing it in place of the running app (see [`install`]).

pub mod install;

use std::fmt;
use std::io;
use std::process::Command;

/// The GitHub repository releases are published to.
pub const REPOSITORY: &str = "Jevin-F/koi";

/// A release version such as `0.1.2`; a leading `v` is accepted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    major: u32,
    minor: u32,
    patch: u32,
}

impl Version {
    /// Parses `0.1.2` or `v0.1.2`; anything else, such as pre-releases, is
    /// not a version.
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.strip_prefix('v').unwrap_or(text).split('.');
        let mut next = || parts.next()?.parse().ok();
        let version = Self {
            major: next()?,
            minor: next()?,
            patch: next()?,
        };
        parts.next().is_none().then_some(version)
    }

    /// The version of this build.
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).expect("the package version is a version")
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

/// Name of the file listing the SHA-256 of each file of a release, in the
/// format of `sha256sum`.
pub const CHECKSUMS: &str = "SHA256SUMS";

/// A published release.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
}

impl Release {
    /// The release's web page.
    pub fn page(&self) -> String {
        format!(
            "https://github.com/{REPOSITORY}/releases/tag/v{}",
            self.version
        )
    }

    /// Where file `name` of the release is downloaded from.
    pub fn download_url(&self, name: &str) -> String {
        format!(
            "https://github.com/{REPOSITORY}/releases/download/v{}/{name}",
            self.version
        )
    }

    /// Name of the disk image built for this machine's processor.
    pub fn disk_image(&self) -> String {
        let arch = match std::env::consts::ARCH {
            "aarch64" => "arm64",
            other => other,
        };
        format!("Koi-{}-{arch}.dmg", self.version)
    }

    /// The release whose page is `url`, such as `.../releases/tag/v0.1.2`.
    fn from_page(url: &str) -> Option<Self> {
        let tag = url.trim_end().rsplit_once("/releases/tag/")?.1;
        Some(Self {
            version: Version::parse(tag)?,
        })
    }
}

/// `curl`, sent through the proxy set in the macOS network settings if
/// any. Apps opened from Finder lack the proxy variables a shell has, and
/// `curl` does not read those settings itself.
pub(crate) fn curl() -> Command {
    let mut command = Command::new("curl");
    let settings = Command::new("scutil").arg("--proxy").output();
    if let Some(proxy) = settings
        .ok()
        .and_then(|output| system_proxy(&String::from_utf8_lossy(&output.stdout)))
    {
        command.args(["--proxy", &proxy]);
    }
    command
}

/// The HTTPS proxy, or else the HTTP one, in `scutil --proxy` output.
fn system_proxy(settings: &str) -> Option<String> {
    let value = |key: &str| {
        settings.lines().find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name.trim() == key).then(|| value.trim().to_owned())
        })
    };
    ["HTTPS", "HTTP"].into_iter().find_map(|scheme| {
        if value(&format!("{scheme}Enable"))? != "1" {
            return None;
        }
        let host = value(&format!("{scheme}Proxy"))?;
        let port = value(&format!("{scheme}Port"))?;
        Some(format!("http://{host}:{port}"))
    })
}

/// Asks GitHub for the latest release, by following the redirect of its
/// `releases/latest` page. The page is not rate-limited like GitHub's API,
/// whose limit a shared proxy address soon exhausts.
pub fn latest_release() -> io::Result<Release> {
    let url = format!("https://github.com/{REPOSITORY}/releases/latest");
    let output = curl()
        .args(["-fsSL", "--max-time", "20", "-o", "/dev/null"])
        .args(["-w", "%{url_effective}"])
        .arg(url)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).trim().to_owned(),
        ));
    }
    let page = String::from_utf8_lossy(&output.stdout);
    Release::from_page(&page).ok_or_else(|| io::Error::other(format!("no release found at {page}")))
}

/// Whether to tell the user about `latest` on their own: it is newer than
/// `current` and they have not been told about it, as `notified` records.
pub fn should_notify(current: Version, latest: Version, notified: Option<&str>) -> bool {
    latest > current && notified.and_then(Version::parse) != Some(latest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(text: &str) -> Version {
        Version::parse(text).unwrap()
    }

    #[test]
    fn parses_and_orders_versions() {
        assert_eq!(version("v0.1.2"), version("0.1.2"));
        assert_eq!(version("0.1.2").to_string(), "0.1.2");
        assert!(version("0.1.10") > version("0.1.9"));
        assert!(version("1.0.0") > version("0.9.9"));
        for text in ["0.1", "0.1.2.3", "0.1.x", "0.2.0-beta", ""] {
            assert_eq!(Version::parse(text), None, "{text}");
        }
        assert_eq!(Version::current().to_string(), env!("CARGO_PKG_VERSION"));
    }

    #[test]
    fn tells_about_each_newer_version_once() {
        let current = version("0.1.1");
        assert!(should_notify(current, version("0.1.2"), None));
        assert!(should_notify(current, version("0.1.2"), Some("0.1.1")));
        assert!(!should_notify(current, version("0.1.2"), Some("0.1.2")));
        assert!(should_notify(current, version("0.2.0"), Some("0.1.2")));
        assert!(!should_notify(current, version("0.1.1"), None));
        assert!(!should_notify(current, version("0.1.0"), None));
    }

    #[test]
    fn finds_the_proxy_in_the_network_settings() {
        let settings = "<dictionary> {\n  HTTPEnable : 1\n  HTTPPort : 8080\n  HTTPProxy : 10.0.0.1\n  HTTPSEnable : 1\n  HTTPSPort : 7897\n  HTTPSProxy : 127.0.0.1\n}";
        assert_eq!(
            system_proxy(settings).as_deref(),
            Some("http://127.0.0.1:7897")
        );
        let http_only = settings.replace("HTTPSEnable : 1", "HTTPSEnable : 0");
        assert_eq!(
            system_proxy(&http_only).as_deref(),
            Some("http://10.0.0.1:8080")
        );
        assert_eq!(system_proxy("<dictionary> {\n  HTTPEnable : 0\n}"), None);
    }

    #[test]
    fn reads_the_release_from_its_page() {
        let release =
            Release::from_page("https://github.com/Jevin-F/koi/releases/tag/v0.1.2\n").unwrap();
        assert_eq!(release.version, version("0.1.2"));
        assert_eq!(
            release.page(),
            "https://github.com/Jevin-F/koi/releases/tag/v0.1.2"
        );
        assert_eq!(
            release.download_url(CHECKSUMS),
            "https://github.com/Jevin-F/koi/releases/download/v0.1.2/SHA256SUMS"
        );
        assert!(release.disk_image().starts_with("Koi-0.1.2-"));
        assert!(release.disk_image().ends_with(".dmg"));
        // Without releases, the page stays on the release list.
        assert_eq!(
            Release::from_page("https://github.com/Jevin-F/koi/releases"),
            None
        );
    }
}

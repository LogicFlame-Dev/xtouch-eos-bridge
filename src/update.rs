//! Update notifications: checks the GitHub releases page for a newer build.
//!
//! The repository comes from `repository` in Cargo.toml, so a renamed repo
//! only needs that line changed (GitHub also redirects the old name).

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::{Context, Result};

/// How often a running app checks again.
pub const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
/// A failed check (offline show network) tries again sooner.
pub const RETRY_AFTER: Duration = Duration::from_secs(30 * 60);

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    /// "2.34.0"
    pub version: String,
    /// "v2.34.0-B"
    pub tag: String,
    /// Release page.
    pub url: String,
    /// The installer for this system, when the release has one.
    pub download: Option<String>,
    pub prerelease: bool,
    /// Release notes, trimmed.
    pub notes: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub enum State {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Available(Release),
    Failed(String),
}

/// Background checker, polled by the UI each frame.
#[derive(Default)]
pub struct Updates {
    state: Arc<Mutex<State>>,
    last: Option<Instant>,
    /// Wall-clock time of the last finished check, for the Setup card.
    pub checked_at: Arc<Mutex<Option<String>>>,
}

impl Updates {
    pub fn state(&self) -> State {
        self.state.lock().unwrap().clone()
    }

    /// Starts a check when one is due (or now, with `force`). `done` runs
    /// when it finishes, to wake the UI.
    pub fn tick(&mut self, include_pre: bool, force: bool, done: impl Fn() + Send + 'static) {
        if self.state() == State::Checking {
            return;
        }
        let wait = match self.state() {
            State::Failed(_) => RETRY_AFTER,
            _ => CHECK_EVERY,
        };
        if !force && self.last.is_some_and(|t| t.elapsed() < wait) {
            return;
        }
        self.last = Some(Instant::now());
        *self.state.lock().unwrap() = State::Checking;
        let (state, checked_at) = (self.state.clone(), self.checked_at.clone());
        std::thread::spawn(move || {
            let result = match fetch(include_pre) {
                Ok(Some(r)) => State::Available(r),
                Ok(None) => State::UpToDate,
                Err(e) => {
                    tracing::debug!("update check failed: {e:#}");
                    State::Failed(format!("{e:#}"))
                }
            };
            if let State::Available(r) = &result {
                tracing::info!("Update available: {} ({})", r.version, r.url);
            }
            *state.lock().unwrap() = result;
            *checked_at.lock().unwrap() = Some(chrono::Local::now().format("%H:%M").to_string());
            done();
        });
    }

    /// Shows a made-up release (preview mode, screenshots).
    pub fn pretend(&mut self, release: Release) {
        *self.state.lock().unwrap() = State::Available(release);
        self.last = Some(Instant::now());
    }

    /// Forget the last result (e.g. after switching test builds on/off).
    pub fn reset(&mut self) {
        if self.state() != State::Checking {
            *self.state.lock().unwrap() = State::Idle;
            self.last = None;
        }
    }
}

/// "owner/name" from Cargo.toml's repository URL.
pub fn repo() -> &'static str {
    env!("CARGO_PKG_REPOSITORY")
        .trim_start_matches("https://github.com/")
        .trim_end_matches('/')
}

pub fn releases_page() -> String {
    format!("https://github.com/{}/releases", repo())
}

fn fetch(include_pre: bool) -> Result<Option<Release>> {
    // TLS uses ring: it builds on Windows, macOS and Linux with no extra
    // tools (aws-lc needs more). Post-quantum key exchange isn't needed to
    // read a release list.
    #[allow(deprecated)]
    let _ = rustls::crypto::ring::default_provider().install_default();
    let url = format!(
        "https://api.github.com/repos/{}/releases?per_page=20",
        repo()
    );
    let body = ureq::get(&url)
        .header(
            "User-Agent",
            concat!("eos-bridge/", env!("CARGO_PKG_VERSION")),
        )
        .header("Accept", "application/vnd.github+json")
        .config()
        .timeout_global(Some(Duration::from_secs(15)))
        .build()
        .call()
        .context("couldn't reach GitHub")?
        .body_mut()
        .read_to_string()?;
    let json: serde_json::Value = serde_json::from_str(&body).context("odd reply from GitHub")?;
    Ok(newest(&json, env!("CARGO_PKG_VERSION"), include_pre))
}

/// "v2.33.0-B" -> (2, 33, 0).
pub fn parse_version(tag: &str) -> Option<(u64, u64, u64)> {
    let v = tag.trim().trim_start_matches(['v', 'V']);
    let v = v.split(['-', '+']).next()?;
    let mut parts = v.split('.').map(|p| p.parse::<u64>().ok());
    let out = (
        parts.next()??,
        parts.next()??,
        parts.next().unwrap_or(Some(0))?,
    );
    Some(out)
}

/// The newest release above `current`, from GitHub's release list.
pub fn newest(json: &serde_json::Value, current: &str, include_pre: bool) -> Option<Release> {
    let current = parse_version(current)?;
    json.as_array()?
        .iter()
        .filter(|r| !r["draft"].as_bool().unwrap_or(false))
        .filter(|r| include_pre || !r["prerelease"].as_bool().unwrap_or(false))
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?;
            let v = parse_version(tag)?;
            (v > current).then_some((v, r))
        })
        .max_by_key(|(v, _)| *v)
        .map(|((a, b, c), r)| Release {
            version: format!("{a}.{b}.{c}"),
            tag: r["tag_name"].as_str().unwrap_or_default().to_string(),
            url: r["html_url"]
                .as_str()
                .map(String::from)
                .unwrap_or_else(releases_page),
            download: installer_for_this_os(r),
            prerelease: r["prerelease"].as_bool().unwrap_or(false),
            notes: r["body"].as_str().unwrap_or_default().trim().to_string(),
        })
}

fn installer_for_this_os(release: &serde_json::Value) -> Option<String> {
    let ext = if cfg!(windows) {
        ".exe"
    } else if cfg!(target_os = "macos") {
        ".dmg"
    } else {
        ".deb"
    };
    release["assets"]
        .as_array()?
        .iter()
        .find(|a| a["name"].as_str().is_some_and(|n| n.ends_with(ext)))
        .and_then(|a| a["browser_download_url"].as_str())
        .map(String::from)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_from_tags() {
        assert_eq!(parse_version("v2.33.0-B"), Some((2, 33, 0)));
        assert_eq!(parse_version("2.4"), Some((2, 4, 0)));
        assert_eq!(parse_version("v1.0.9"), Some((1, 0, 9)));
        assert_eq!(parse_version("nightly"), None);
    }

    #[test]
    fn picks_the_newest_newer_release() {
        let json = serde_json::json!([
            {"tag_name": "v2.35.0-B", "prerelease": true, "draft": true, "html_url": "d"},
            {"tag_name": "v2.34.1-B", "prerelease": true, "html_url": "pre",
             "assets": [{"name": "EosBridge-Setup-2.34.1.exe", "browser_download_url": "x.exe"},
                        {"name": "EosBridge-2.34.1-macos.dmg", "browser_download_url": "x.dmg"},
                        {"name": "eos-bridge_2.34.1_amd64.deb", "browser_download_url": "x.deb"}]},
            {"tag_name": "v2.34.0", "prerelease": false, "html_url": "stable"},
            {"tag_name": "v2.33.0-B", "prerelease": true, "html_url": "same"},
            {"tag_name": "v1.0.9", "html_url": "old"}
        ]);
        let r = newest(&json, "2.33.0", true).unwrap();
        assert_eq!((r.version.as_str(), r.url.as_str()), ("2.34.1", "pre"));
        assert!(r.download.is_some());
        let r = newest(&json, "2.33.0", false).unwrap();
        assert_eq!(r.url, "stable");
        assert_eq!(newest(&json, "2.34.1", true), None);
    }
}

#[cfg(test)]
mod live {
    /// Real request; run with `cargo test -- --ignored live_check`.
    #[test]
    #[ignore]
    fn live_check() {
        println!("{:?}", super::fetch(true));
    }
}

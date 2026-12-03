//! The stale-while-revalidate cache behind the network-backed quota
//! modules. Renders only read the disk ([`Source::read`]). A stale cache
//! spawns `ccstatuskit <flag>`, a detached process that refreshes it
//! ([`Source::refresh`]), so renders never wait on the network.
//!
//! Every source talks to an unofficial endpoint that may break without
//! notice. A mkdir-based lock (stale after 60s) prevents refresh stampedes
//! across concurrent sessions.

use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, SystemTime};

/// Where one source keeps its cache and how its refresh is invoked.
pub struct Source {
    /// The last payload that passed the source's plausibility check.
    pub cache_file: &'static str,
    /// mkdir-based lock held by a running refresh.
    pub lock_dir: &'static str,
    /// argv[1] that runs this source's refresh.
    pub flag: &'static str,
}

/// Claude scoped quotas, from the OAuth usage endpoint Claude Code uses.
pub const CLAUDE_USAGE: Source = Source {
    cache_file: "usage.json",
    lock_dir: "refresh.lock.d",
    flag: "--refresh-usage",
};

impl Source {
    /// Serves the cache as it is on disk, after spawning a background
    /// refresh when it is older than `ttl`. `envs` go to the refresh.
    pub fn read(
        &self,
        dir: &Path,
        ttl: Duration,
        auto_refresh: bool,
        envs: &[(&str, &str)],
    ) -> Option<String> {
        let path = dir.join(self.cache_file);
        let fresh = age(&path).is_some_and(|age| age < ttl);
        if !fresh && auto_refresh {
            self.spawn(envs);
        }
        std::fs::read_to_string(path).ok()
    }

    fn spawn(&self, envs: &[(&str, &str)]) {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let _ = std::process::Command::new(exe)
            .arg(self.flag)
            .envs(envs.iter().copied())
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
    }

    /// Atomically replaces the cache with what `fetch` returns, when it
    /// passes `plausible`: error bodies are never persisted. Does nothing
    /// while another refresh holds the lock.
    pub fn refresh(
        &self,
        dir: &Path,
        fetch: impl FnOnce() -> Option<String>,
        plausible: impl FnOnce(&str) -> bool,
    ) {
        let _ = std::fs::create_dir_all(dir);
        let lock = dir.join(self.lock_dir);
        if !acquire(&lock) {
            return;
        }
        if let Some(body) = fetch().filter(|body| plausible(body)) {
            let tmp = dir.join(format!("{}.tmp", self.cache_file));
            if std::fs::write(&tmp, &body).is_ok() {
                let _ = std::fs::rename(&tmp, dir.join(self.cache_file));
            }
        }
        let _ = std::fs::remove_dir(&lock);
    }
}

/// Time since `path` was last modified; `None` when it is missing or its
/// mtime is unreadable or in the future.
fn age(path: &Path) -> Option<Duration> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    SystemTime::now().duration_since(modified).ok()
}

/// Takes the mkdir lock, breaking one older than 60s (a crashed refresh).
fn acquire(lock: &Path) -> bool {
    if std::fs::create_dir(lock).is_ok() {
        return true;
    }
    let crashed = age(lock).is_some_and(|age| age.as_secs() > 60);
    if !crashed {
        return false;
    }
    let _ = std::fs::remove_dir(lock);
    std::fs::create_dir(lock).is_ok()
}

/// `ccstatuskit --refresh-usage`.
pub fn run_usage() {
    #[cfg(feature = "scoped-usage")]
    {
        let config = crate::config::Config::load();
        if let Some(dir) = config
            .usage
            .cache_dir
            .or_else(crate::config::default_cache_dir)
        {
            CLAUDE_USAGE.refresh(&dir, fetch_usage, |body| {
                serde_json::from_str::<serde_json::Value>(body)
                    .is_ok_and(|doc| doc.get("limits").is_some())
            });
        }
    }
}

#[cfg(feature = "scoped-usage")]
fn fetch_usage() -> Option<String> {
    let token = crate::auth::read_token()?;
    let version = std::env::var("CCSTATUSKIT_CC_VERSION").unwrap_or_else(|_| "2.0.0".to_string());
    ureq::get("https://api.anthropic.com/api/oauth/usage")
        .set("Authorization", &format!("Bearer {token}"))
        .set("anthropic-beta", "oauth-2025-04-20")
        .set("User-Agent", &format!("claude-code/{version}"))
        .set("Content-Type", "application/json")
        .timeout(Duration::from_secs(6))
        .call()
        .ok()?
        .into_string()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::CLAUDE_USAGE;
    use std::path::Path;

    fn cache(dir: &Path) -> Option<String> {
        std::fs::read_to_string(dir.join(CLAUDE_USAGE.cache_file)).ok()
    }

    #[test]
    fn refresh_persists_a_plausible_payload_and_releases_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        CLAUDE_USAGE.refresh(dir.path(), || Some("new".to_string()), |_| true);
        assert_eq!(cache(dir.path()).as_deref(), Some("new"));
        assert!(!dir.path().join(CLAUDE_USAGE.lock_dir).exists());
    }

    #[test]
    fn refresh_keeps_the_cache_when_the_payload_is_implausible() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(CLAUDE_USAGE.cache_file), "old").unwrap();
        CLAUDE_USAGE.refresh(dir.path(), || Some("error".to_string()), |_| false);
        assert_eq!(cache(dir.path()).as_deref(), Some("old"));
    }

    #[test]
    fn refresh_keeps_the_cache_when_the_fetch_fails() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(CLAUDE_USAGE.cache_file), "old").unwrap();
        CLAUDE_USAGE.refresh(dir.path(), || None, |_| true);
        assert_eq!(cache(dir.path()).as_deref(), Some("old"));
    }

    #[test]
    fn refresh_skips_while_another_refresh_holds_the_lock() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(CLAUDE_USAGE.lock_dir)).unwrap();
        CLAUDE_USAGE.refresh(dir.path(), || panic!("fetched while locked"), |_| true);
        assert_eq!(cache(dir.path()), None);
        assert!(dir.path().join(CLAUDE_USAGE.lock_dir).exists());
    }

    #[cfg(unix)]
    #[test]
    fn refresh_breaks_a_lock_left_by_a_crashed_refresh() {
        let dir = tempfile::tempdir().unwrap();
        let lock = dir.path().join(CLAUDE_USAGE.lock_dir);
        std::fs::create_dir(&lock).unwrap();
        let crashed = std::time::SystemTime::now() - std::time::Duration::from_secs(61);
        std::fs::File::open(&lock)
            .unwrap()
            .set_modified(crashed)
            .unwrap();
        CLAUDE_USAGE.refresh(dir.path(), || Some("new".to_string()), |_| true);
        assert_eq!(cache(dir.path()).as_deref(), Some("new"));
    }
}

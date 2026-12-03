use std::path::Path;
use std::process::Stdio;
use std::time::{Duration, SystemTime};

pub struct Source {
    /// The last payload that passed the source's plausibility check.
    pub cache_file: &'static str,
    pub lock_dir: &'static str,
    /// Touched by a render right before it spawns a refresh.
    pub attempt_marker: &'static str,
    /// argv[1] that runs this source's refresh.
    pub flag: &'static str,
}

pub const CLAUDE_USAGE: Source = Source {
    cache_file: "usage.json",
    lock_dir: "refresh.lock.d",
    attempt_marker: "usage.attempt",
    flag: "--refresh-usage",
};

pub const CURSOR_USAGE: Source = Source {
    cache_file: "cursor.json",
    lock_dir: "cursor-refresh.lock.d",
    attempt_marker: "cursor.attempt",
    flag: "--refresh-cursor",
};

/// A cache read: the body as it is on disk, and how long ago a refresh
/// last wrote it (`None` when the mtime is unreadable or in the future).
pub struct Cached {
    pub body: String,
    pub age: Option<Duration>,
}

impl Source {
    /// Serves the cache as it is on disk, after spawning a background
    /// refresh when [`should_spawn`] says one is due. `envs` go to the
    /// refresh.
    pub fn read(
        &self,
        dir: &Path,
        ttl: Duration,
        auto_refresh: bool,
        envs: &[(&str, &str)],
    ) -> Option<Cached> {
        let path = dir.join(self.cache_file);
        let marker = dir.join(self.attempt_marker);
        let cache_age = age(&path);
        if auto_refresh
            && should_spawn(cache_age, age(&marker), ttl)
            && record_attempt(dir, &marker)
        {
            self.spawn(envs);
        }
        let body = std::fs::read_to_string(path).ok()?;
        Some(Cached {
            body,
            age: cache_age,
        })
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

fn should_spawn(cache_age: Option<Duration>, attempt_age: Option<Duration>, ttl: Duration) -> bool {
    let recent = |age: Option<Duration>| age.is_some_and(|age| age < ttl);
    !recent(cache_age) && !recent(attempt_age)
}

fn record_attempt(dir: &Path, marker: &Path) -> bool {
    let _ = std::fs::create_dir_all(dir);
    std::fs::File::create(marker)
        .and_then(|file| file.set_modified(SystemTime::now()))
        .is_ok()
}

fn age(path: &Path) -> Option<Duration> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    SystemTime::now().duration_since(modified).ok()
}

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

pub fn run_cursor() {
    #[cfg(feature = "cursor-usage")]
    {
        let config = crate::config::Config::load();
        if let Some(dir) = config
            .cursor
            .cache_dir
            .or_else(crate::config::default_cache_dir)
        {
            CURSOR_USAGE.refresh(&dir, fetch_cursor, crate::modules::cursor::is_usable);
        }
    }
}

#[cfg(feature = "cursor-usage")]
fn fetch_cursor() -> Option<String> {
    let token = crate::auth::read_cursor_token()?;
    ureq::AgentBuilder::new()
        .redirects(0)
        .timeout(Duration::from_secs(6))
        .build()
        .post("https://api2.cursor.sh/aiserver.v1.DashboardService/GetCurrentPeriodUsage")
        .set("Authorization", &format!("Bearer {token}"))
        .set("Content-Type", "application/json")
        .set("Connect-Protocol-Version", "1")
        .send_string("{}")
        .ok()?
        .into_string()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::{CLAUDE_USAGE, should_spawn};
    use std::path::Path;
    use std::time::Duration;

    const TTL: Duration = Duration::from_secs(120);
    const RECENT: Option<Duration> = Some(Duration::from_secs(30));
    const OLD: Option<Duration> = Some(Duration::from_secs(600));

    #[test]
    fn a_fresh_cache_never_spawns() {
        for attempt in [None, RECENT, OLD] {
            assert!(!should_spawn(RECENT, attempt, TTL), "attempt {attempt:?}");
        }
    }

    #[test]
    fn a_stale_or_missing_cache_spawns_when_no_attempt_is_on_record() {
        for cache in [None, OLD] {
            assert!(should_spawn(cache, None, TTL), "cache {cache:?}");
        }
    }

    #[test]
    fn a_failed_refresh_is_retried_once_per_ttl_not_on_every_render() {
        for cache in [None, OLD] {
            assert!(!should_spawn(cache, RECENT, TTL), "cache {cache:?}");
            assert!(should_spawn(cache, OLD, TTL), "cache {cache:?}");
        }
    }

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

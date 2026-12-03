//! Token lookup for the quota fetches: Claude's OAuth token for scoped
//! usage, and the Cursor agent CLI's access token for Cursor usage. Tokens
//! are read at call time and never logged, cached, or included in any
//! output.

use std::path::PathBuf;

pub fn read_token() -> Option<String> {
    if let Some(token) = token_from_credentials_file() {
        return Some(token);
    }
    #[cfg(target_os = "macos")]
    if let Some(token) = token_from_keychain() {
        return Some(token);
    }
    None
}

fn token_from_credentials_file() -> Option<String> {
    let path = std::env::home_dir()?.join(".claude/.credentials.json");
    let body = std::fs::read_to_string(path).ok()?;
    token_from_json(&body)
}

fn token_from_json(body: &str) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(body).ok()?;
    doc.pointer("/claudeAiOauth/accessToken")?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

const KEYCHAIN_SERVICE: &str = "Claude Code-credentials";

#[cfg(target_os = "macos")]
fn token_from_keychain() -> Option<String> {
    let user = std::env::var("USER").ok();
    token_from_keychain_with(run_security, user.as_deref())
}

#[cfg(target_os = "macos")]
fn run_security(args: &[&str]) -> Option<String> {
    let output = std::process::Command::new("security")
        .args(args)
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// Looks the token up under the account Claude Code writes to first. Other
/// tools can store items under the same service name with another account,
/// and an account-less lookup returns whichever item the keychain lists
/// first, so it is only the fallback.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn token_from_keychain_with(
    security: impl Fn(&[&str]) -> Option<String>,
    user: Option<&str>,
) -> Option<String> {
    let lookup = |account: Option<&str>| {
        let mut args = vec!["find-generic-password"];
        if let Some(account) = account {
            args.extend(["-a", account]);
        }
        args.extend(["-s", KEYCHAIN_SERVICE, "-w"]);
        security(&args).and_then(|body| token_from_json(&body))
    };
    keychain_account(user)
        .and_then(|account| lookup(Some(&account)))
        .or_else(|| lookup(None))
}

/// The keychain account Claude Code uses: `$USER`, or `claude-code-user`
/// when `$USER` has characters outside `[A-Za-z0-9._-]`. Claude Code reads
/// the OS user name when `$USER` is unset; that case is left to the
/// account-less fallback.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn keychain_account(user: Option<&str>) -> Option<String> {
    let user = user.filter(|u| !u.is_empty())?;
    let valid = user
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    Some(if valid { user } else { "claude-code-user" }.to_string())
}

/// The Cursor access token: the keychain item the Cursor agent CLI writes
/// on macOS, then the CLI's credentials file. Tokens the CLI keeps in the
/// Linux or Windows secret store are not read.
pub fn read_cursor_token() -> Option<String> {
    #[cfg(target_os = "macos")]
    if let Some(token) = cursor_token_from_keychain_with(run_security) {
        return Some(token);
    }
    let env_path = |name| {
        std::env::var_os(name)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
    };
    let path = cursor_auth_path(
        std::env::home_dir(),
        env_path("APPDATA"),
        env_path("XDG_CONFIG_HOME"),
    )?;
    cursor_token_from_auth_json(&std::fs::read_to_string(path).ok()?)
}

/// The agent CLI stores the raw token, not JSON. `security -w` prints it
/// with a trailing newline.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn cursor_token_from_keychain_with(security: impl Fn(&[&str]) -> Option<String>) -> Option<String> {
    let args = [
        "find-generic-password",
        "-s",
        "cursor-access-token",
        "-a",
        "cursor-user",
        "-w",
    ];
    let secret = security(&args)?;
    let token = secret.trim();
    (!token.is_empty()).then(|| token.to_string())
}

/// Where the agent CLI keeps its credentials file on this OS.
fn cursor_auth_path(
    home: Option<PathBuf>,
    appdata: Option<PathBuf>,
    xdg_config_home: Option<PathBuf>,
) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        Some(home?.join(".cursor").join("auth.json"))
    } else if cfg!(windows) {
        Some(appdata?.join("Cursor").join("auth.json"))
    } else {
        let config = xdg_config_home.or_else(|| Some(home?.join(".config")))?;
        Some(config.join("cursor").join("auth.json"))
    }
}

/// `accessToken` from the credentials file. A file whose token lives in
/// the OS secret store (`"storedIn": "os-secret-store"`) has none.
fn cursor_token_from_auth_json(body: &str) -> Option<String> {
    let doc: serde_json::Value = serde_json::from_str(body).ok()?;
    doc.get("accessToken")?
        .as_str()
        .filter(|s| !s.is_empty())
        .map(|s| s.to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        cursor_auth_path, cursor_token_from_auth_json, cursor_token_from_keychain_with,
        keychain_account, token_from_json, token_from_keychain_with,
    };
    use std::path::PathBuf;

    #[test]
    fn extracts_access_token() {
        let body = r#"{"claudeAiOauth":{"accessToken":"tok-123","refreshToken":"r"}}"#;
        assert_eq!(token_from_json(body).as_deref(), Some("tok-123"));
    }

    #[test]
    fn missing_or_empty_token_is_none() {
        assert_eq!(token_from_json(r#"{"claudeAiOauth":{}}"#), None);
        assert_eq!(
            token_from_json(r#"{"claudeAiOauth":{"accessToken":""}}"#),
            None
        );
        assert_eq!(token_from_json("not json"), None);
    }

    /// Fake `security`: answers like a keychain holding `items`
    /// (account, secret), listed in keychain order.
    fn fake_security<'a>(
        items: &'a [(&'a str, &'a str)],
    ) -> impl Fn(&[&str]) -> Option<String> + 'a {
        move |args: &[&str]| {
            let account = args.iter().position(|a| *a == "-a").map(|i| args[i + 1]);
            items
                .iter()
                .find(|(acct, _)| account.is_none_or(|a| a == *acct))
                .map(|(_, secret)| secret.to_string())
        }
    }

    #[test]
    fn keychain_prefers_the_item_under_the_login_account() {
        // Another tool stored an item under the same service name with a
        // different account, and the keychain lists it first.
        let items = [
            ("unknown", r#"{"mcpOAuth":{}}"#),
            ("alice", r#"{"claudeAiOauth":{"accessToken":"tok-alice"}}"#),
        ];
        assert_eq!(
            token_from_keychain_with(fake_security(&items), Some("alice")).as_deref(),
            Some("tok-alice")
        );
    }

    #[test]
    fn keychain_falls_back_to_any_account() {
        let items = [("someone", r#"{"claudeAiOauth":{"accessToken":"tok-x"}}"#)];
        assert_eq!(
            token_from_keychain_with(fake_security(&items), Some("alice")).as_deref(),
            Some("tok-x")
        );
        assert_eq!(
            token_from_keychain_with(fake_security(&items), None).as_deref(),
            Some("tok-x")
        );
    }

    #[test]
    fn keychain_account_follows_claude_code() {
        assert_eq!(keychain_account(Some("alice")).as_deref(), Some("alice"));
        assert_eq!(
            keychain_account(Some("r.k-1_2")).as_deref(),
            Some("r.k-1_2")
        );
        assert_eq!(
            keychain_account(Some("has space")).as_deref(),
            Some("claude-code-user")
        );
        assert_eq!(keychain_account(Some("")), None);
        assert_eq!(keychain_account(None), None);
    }

    #[test]
    fn cursor_keychain_reads_the_agent_cli_item_as_a_raw_token() {
        let security = |args: &[&str]| {
            let item = [
                "find-generic-password",
                "-s",
                "cursor-access-token",
                "-a",
                "cursor-user",
                "-w",
            ];
            (args == item).then(|| "tok-cursor\n".to_string())
        };
        assert_eq!(
            cursor_token_from_keychain_with(security).as_deref(),
            Some("tok-cursor")
        );
    }

    #[test]
    fn cursor_keychain_without_a_token_is_none() {
        assert_eq!(cursor_token_from_keychain_with(|_| None), None);
        assert_eq!(
            cursor_token_from_keychain_with(|_| Some("\n".to_string())),
            None
        );
    }

    #[test]
    fn cursor_auth_file_yields_its_access_token() {
        let body = r#"{"accessToken":"tok-file","refreshToken":"r"}"#;
        assert_eq!(
            cursor_token_from_auth_json(body).as_deref(),
            Some("tok-file")
        );
    }

    #[test]
    fn cursor_auth_file_pointing_at_the_os_secret_store_is_none() {
        let body = r#"{"storedIn":"os-secret-store"}"#;
        assert_eq!(cursor_token_from_auth_json(body), None);
        assert_eq!(cursor_token_from_auth_json(r#"{"accessToken":""}"#), None);
        assert_eq!(cursor_token_from_auth_json("not json"), None);
    }

    #[test]
    fn cursor_auth_path_follows_the_agent_cli() {
        let home = Some(PathBuf::from("/home/u"));
        let appdata = Some(PathBuf::from("/appdata"));
        let xdg = Some(PathBuf::from("/xdg"));
        let path = cursor_auth_path(home.clone(), appdata.clone(), xdg);
        let fallback = cursor_auth_path(home, appdata, None);
        if cfg!(target_os = "macos") {
            assert_eq!(path, Some(PathBuf::from("/home/u/.cursor/auth.json")));
            assert_eq!(fallback, path);
        } else if cfg!(windows) {
            assert_eq!(path, Some(PathBuf::from("/appdata/Cursor/auth.json")));
            assert_eq!(fallback, path);
        } else {
            assert_eq!(path, Some(PathBuf::from("/xdg/cursor/auth.json")));
            assert_eq!(
                fallback,
                Some(PathBuf::from("/home/u/.config/cursor/auth.json"))
            );
        }
    }
}

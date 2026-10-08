//! OAuth token lookup for the scoped-usage fetch. The token is read at call
//! time and never logged, cached, or included in any output.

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

#[cfg(test)]
mod tests {
    use super::{keychain_account, token_from_json, token_from_keychain_with};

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
}
